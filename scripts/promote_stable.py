"""Prepare the verified checkout and invoke the protected Stable publisher."""

import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

from component_archive import json_object


PUBLISHER = Path("scripts/installer/publish_promoted_candidate.ps1")


def promote(inherited_env):
    env = dict(inherited_env)
    record = env.pop("PROMOTION_RECORD", "")
    reserve = env.pop("RESERVE_ARCHIVE_URL", "")
    if not record.strip():
        raise ValueError("Missing the protected stable promotion record.")
    try:
        schema = json_object(record).get("schema")
    except ValueError:
        raise ValueError("The protected Stable promotion record is invalid.") from None
    if type(schema) is not int or schema != 2:
        raise ValueError("The current Stable workflow requires a minimum acceptance record from master.")
    use_reserve = env["USE_RESERVE"] == "true"
    if use_reserve and not reserve:
        raise ValueError("The protected Stable reserve URL is missing.")
    workspace = Path(env["GITHUB_WORKSPACE"]).resolve(strict=True)
    temp = Path(env["RUNNER_TEMP"]).resolve(strict=True)
    tag = env["RELEASE_TAG"]
    commit, tag_object, trusted_commit = (env[key] for key in ("RELEASE_COMMIT", "RELEASE_TAG_OBJECT", "GITHUB_SHA"))
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) or not all(
        re.fullmatch(r"[0-9a-f]{40}", value) for value in (commit, tag_object, trusted_commit)
    ):
        raise ValueError("Expected the verified Stable tag, tag object and commit.")
    ref = f"refs/tags/{tag}"
    for args, expected, message in (
        (("HEAD",), trusted_commit, "The publication scripts must come from the selected master commit."),
        (("--verify", ref), tag_object, "The checked-out release tag differs from the verified request."),
        (("--verify", f"{ref}^{{commit}}"), commit, "The checked-out release commit differs from the verified request."),
    ):
        actual = subprocess.check_output(["git", "rev-parse", *args], cwd=workspace, env=env, text=True).strip()
        if actual != expected:
            raise ValueError(message)

    with TemporaryDirectory(dir=temp, prefix="stable-release-") as directory:
        scratch = Path(directory)
        record_path = scratch / "promotion-record.json"
        record_path.write_bytes(record.encode("utf-8"))
        checkout = scratch / "checkout"
        subprocess.run(["git", "worktree", "add", "--detach", checkout, commit], cwd=workspace, env=env, check=True)
        try:
            command = ["pwsh", "-NoProfile", "-NonInteractive", "-File", workspace / PUBLISHER,
                       "-Tag", tag, "-Commit", commit, "-TagObject", tag_object,
                       "-PromotionRecordPath", record_path, "-OutputDirectory", temp / "stable-candidate"]
            if use_reserve:
                command += ["-ReserveUrl", reserve]
            subprocess.run(command, cwd=checkout, env=env, check=True)
        finally:
            subprocess.run(["git", "worktree", "remove", "--force", checkout], cwd=workspace, env=env, check=True)


if __name__ == "__main__":
    try:
        promote(os.environ)
    except subprocess.CalledProcessError as error:
        # A nested command may contain the private reserve URL.
        raise SystemExit(f"Stable promotion command failed with exit code {error.returncode}.") from None
    except (OSError, KeyError, ValueError) as error:
        raise SystemExit(f"Stable promotion: {error}") from None
