"""Prepare the verified checkout and invoke the protected Stable publisher."""

import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
from zipfile import BadZipFile

from component_archive import json_object
from publish_stable import promote_candidate
from stable_release_record import OBJECT_ID, RECORD_SCOPES, version_for_tag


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
    if type(schema) is not int or schema not in RECORD_SCOPES:
        raise ValueError("The current Stable workflow requires a supported promotion record from master.")
    use_reserve = env["USE_RESERVE"] == "true"
    if use_reserve and not reserve:
        raise ValueError("The protected Stable reserve URL is missing.")
    workspace = Path(env["GITHUB_WORKSPACE"]).resolve(strict=True)
    temp = Path(env["RUNNER_TEMP"]).resolve(strict=True)
    tag = env["RELEASE_TAG"]
    version_for_tag(tag)
    commit, tag_object, trusted_commit = (env[key] for key in ("RELEASE_COMMIT", "RELEASE_TAG_OBJECT", "GITHUB_SHA"))
    if not all(re.fullmatch(OBJECT_ID, value) for value in (commit, tag_object, trusted_commit)):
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
            return promote_candidate(checkout, env, tag, commit, tag_object, record_path,
                                     reserve if use_reserve else "")
        finally:
            subprocess.run(["git", "worktree", "remove", "--force", checkout], cwd=workspace, env=env, check=True)


if __name__ == "__main__":
    try:
        print(promote(os.environ))
    except subprocess.CalledProcessError as error:
        raise SystemExit(f"Stable promotion command failed with exit code {error.returncode}.") from None
    except (OSError, KeyError, ValueError, TypeError, AttributeError, BadZipFile) as error:
        raise SystemExit(f"Stable promotion: {error}") from None
