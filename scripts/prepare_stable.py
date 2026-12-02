"""Verify a retained Stable build and seal its approval against a local annotated tag."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
from tempfile import TemporaryDirectory
from zipfile import BadZipFile

from component_archive import json_object
from publish_stable import GitHub, checked_payload
from stable_candidate_provenance import discover_provenance
from stable_release_record import (
    BUILD_SCHEMA, BUILD_SCOPE, OBJECT_ID, PAYLOAD_DIGESTS, POSITIVE_ID, REPOSITORY, REPOSITORY_ID,
    TRAILER, WORKFLOW_PATH, confirm_tag_binding, matches, validate_candidate, version_for_tag,
)
from verify_candidate import SHA256, installer_version, unpack, verify


ROOT = Path(__file__).resolve().parents[1]
BASELINE = "scripts/installer/stable-upgrade-baseline.lock.json"
ARCHIVE = "candidate.zip"
DRAFT = "approved-draft.json"


def git(checkout, env, *args):
    return subprocess.check_output(["git", *args], cwd=checkout, env=env | {"GIT_NO_REPLACE_OBJECTS": "1"})


def baseline_hash(checkout, env, commit, version):
    if not matches(OBJECT_ID, commit) or git(checkout, env, "rev-parse", "--verify", "HEAD").strip() != commit.encode("ascii"):
        raise ValueError("Check out the exact candidate commit before preparing its approval.")
    baseline = json_object(git(checkout, env, "show", f"{commit}:{BASELINE}"))
    previous = installer_version(baseline["version"])
    if tuple(map(int, version.split("."))) <= tuple(map(int, previous.split("."))):
        raise ValueError("The Stable candidate must be newer than the checkout's pinned previous installer.")
    if not matches(SHA256, baseline.get("sha256")):
        raise ValueError("The checkout is missing the exact previous Stable Setup digest.")
    return baseline["sha256"]


def prepare(args, checkout, env):
    version = version_for_tag(args.tag)
    if not all(matches(POSITIVE_ID, value) for value in (args.workflow_id, args.run_id, args.run_attempt, args.artifact_id)):
        raise ValueError("Supply the exact positive workflow, run, attempt and artifact IDs.")
    if not all(matches(SHA256, value) for value in (args.artifact_sha256, args.sums_sha256)):
        raise ValueError("Supply the exact candidate ZIP and checksum-list SHA-256 digests.")
    previous = baseline_hash(checkout, env, args.commit, version)
    output = args.output_directory.absolute()
    if os.path.lexists(output):
        raise FileExistsError(f"Choose a new Stable candidate directory: {output}")
    github = GitHub(checkout, env)
    pins = {
        "commit": args.commit, "workflow_id": args.workflow_id, "run_id": args.run_id, "run_attempt": args.run_attempt,
        "artifact_id": args.artifact_id, "artifact_sha256": args.artifact_sha256,
    }
    route, origin = discover_provenance(github, version=version, **pins)
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent, prefix="stable-prepare-") as scratch:
        staged = Path(scratch) / "verified"
        directory = staged / "candidate"
        directory.mkdir(parents=True)
        archive = staged / ARCHIVE
        github.download_artifact(route, archive)
        unpack(directory, archive, args.artifact_sha256, version)
        verified = verify(directory, args.commit, args.sums_sha256, version)
        candidate = {
            "scope": BUILD_SCOPE, "repository": REPOSITORY, "repository_id": REPOSITORY_ID,
            "workflow_path": WORKFLOW_PATH, **pins, **origin, "installer_version": version,
            "sums_sha256": args.sums_sha256, "baseline_setup_sha256": previous,
            **{field: verified[key] for field, key in PAYLOAD_DIGESTS.items()},
        }
        checked_payload(directory, candidate, verified=verified)
        approved_at = datetime.now(timezone.utc).isoformat()
        candidate["verified_at"] = approved_at
        draft = {"schema": BUILD_SCHEMA, "tag": args.tag, "candidate": candidate, "approved_at": approved_at}
        validate_candidate(candidate, args.tag, args.commit, previous, schema=BUILD_SCHEMA, approved_at=approved_at)
        data = json.dumps(draft, separators=(",", ":"), ensure_ascii=True).encode("ascii")
        (staged / DRAFT).write_bytes(data)
        if os.path.lexists(output):
            raise FileExistsError(f"Choose a new Stable candidate directory: {output}")
        staged.rename(output)
    return output / DRAFT, hashlib.sha256(data).hexdigest()


def local_tag(checkout, env, tag, commit):
    ref = f"refs/tags/{tag}"
    object_id = git(checkout, env, "rev-parse", "--verify", ref).decode("ascii").strip()
    if not matches(OBJECT_ID, object_id) or git(checkout, env, "cat-file", "-t", object_id).strip() != b"tag":
        raise ValueError("The release requires a local annotated tag.")
    contents = git(checkout, env, "cat-file", "tag", object_id).decode("utf-8")
    headers, separator, message = contents.partition("\n\n")
    if not separator or headers.splitlines()[:3] != [f"object {commit}", "type commit", f"tag {tag}"]:
        raise ValueError("The local annotated tag must point directly to the exact candidate commit.")
    tagger = re.search(r"(?m)^tagger .+ ([0-9]+) [+-][0-9]{4}$", headers)
    if not tagger:
        raise ValueError("The local annotated tag must have a dated tagger.")
    date = datetime.fromtimestamp(int(tagger[1]), timezone.utc).isoformat()
    return object_id, {"message": message, "tagger": {"date": date}}


def read_draft(path, expected):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode)
            or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
        raise ValueError("Expected the approved draft as a regular file.")
    with path.open("rb") as stream:
        data = stream.read((48 << 10) + 1)
    if len(data) > 48 << 10:
        raise ValueError("Stable approval draft exceeds the protected input size.")
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("Approved draft SHA-256 differs from the supplied pin.")
    draft = json_object(data.decode("utf-8"))
    schema = draft.get("schema")
    if (set(draft) != {"schema", "tag", "candidate", "approved_at"} or type(schema) is not int
            or schema != BUILD_SCHEMA or not data.endswith(b"}") or not isinstance(draft["candidate"], dict)):
        raise ValueError("Expected an exact schema 3 Stable approval draft.")
    return draft, data


def seal(args, checkout, env):
    if not matches(SHA256, args.approved_draft_sha256):
        raise ValueError("Supply the approved draft's exact SHA-256 digest.")
    draft, data = read_draft(args.approved_draft, args.approved_draft_sha256)
    candidate, tag = draft["candidate"], draft["tag"]
    commit, version = candidate.get("commit"), version_for_tag(tag)
    previous = baseline_hash(checkout, env, commit, version)
    validate_candidate(candidate, tag, commit, previous, schema=BUILD_SCHEMA, approved_at=draft["approved_at"])
    tag_object, annotation = local_tag(checkout, env, tag, commit)
    record = draft | {"tag_object": tag_object}
    sealed = data[:-1] + f',"tag_object":"{tag_object}"}}'.encode("ascii")
    if len(sealed) > 48 << 10:
        raise ValueError("Sealed Stable approval exceeds the protected input size.")
    confirm_tag_binding(annotation, record, sealed)
    archive = args.approved_draft.with_name(ARCHIVE)
    with TemporaryDirectory(dir=archive.parent, prefix="stable-seal-") as scratch:
        directory = Path(scratch)
        unpack(directory, archive, candidate["artifact_sha256"], version)
        checked_payload(directory, candidate)
    if git(checkout, env, "rev-parse", "--verify", f"refs/tags/{tag}").strip() != tag_object.encode("ascii"):
        raise ValueError("The annotated tag changed while sealing the approved draft.")
    with args.output_file.open("xb") as stream:
        stream.write(sealed)
    return args.output_file


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare_parser = commands.add_parser("prepare", help="Download and verify the exact retained Stable build")
    for name in ("tag", "commit", "workflow-id", "run-id", "run-attempt", "artifact-id", "artifact-sha256", "sums-sha256"):
        prepare_parser.add_argument(f"--{name}", required=True)
    prepare_parser.add_argument("--output-directory", type=Path, required=True)
    seal_parser = commands.add_parser("seal", help="Bind the approved draft to its local annotated tag")
    seal_parser.add_argument("--approved-draft", type=Path, required=True)
    seal_parser.add_argument("--approved-draft-sha256", required=True)
    seal_parser.add_argument("--output-file", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == "prepare":
            draft, digest = prepare(args, ROOT, dict(os.environ))
            print(f"{draft}\n{TRAILER}: {digest}")
        else:
            print(seal(args, ROOT, dict(os.environ)))
    except subprocess.CalledProcessError as error:
        parser.exit(1, f"Stable approval command failed with exit code {error.returncode}.\n")
    except (OSError, ValueError, KeyError, TypeError, AttributeError, BadZipFile) as error:
        parser.exit(1, f"Stable approval: {error}\n")


if __name__ == "__main__":
    main()
