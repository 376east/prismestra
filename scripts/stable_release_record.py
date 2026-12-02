"""Check the Stable promotion record and its binding to an annotated tag."""

from datetime import datetime, timezone
import hashlib
import re
import stat

from component_archive import json_object
from verify_candidate import SHA256, installer_version


REPOSITORY = "376east/prismestra"
REPOSITORY_ID = "1450402221"
WORKFLOW_PATH = ".github/workflows/windows.yml"
SCOPE = "github_minimum_candidate_provenance_and_bytes"
BUILD_SCHEMA = 3
BUILD_SCOPE = "github_stable_build_provenance_and_bytes"
RECORD_SCOPES = {2: SCOPE, BUILD_SCHEMA: BUILD_SCOPE}
OBJECT_ID = r"[0-9a-f]{40}"
POSITIVE_ID = r"[1-9][0-9]*"
STABLE_TAG = r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}"
ID_FIELDS = ("workflow_id", "run_id", "run_attempt", "candidate_job_id", "artifact_id")
TIME_FIELDS = ("build_started_at", "candidate_job_started_at", "verified_at", "artifact_expires_at")
PAYLOAD_DIGESTS = {
    "setup_sha256": "SetupSha256", "offline_setup_sha256": "OfflineSetupSha256",
    "install_manifest_sha256": "ManifestSha256", "offline_install_manifest_sha256": "OfflineManifestSha256",
    "sources_sha256": "SourcesSha256", "build_receipt_sha256": "BuildReceiptSha256",
    "app_sha256": "AppSha256", "backend_sha256": "BackendSha256",
}
BUILD_DIGEST_FIELDS = (*PAYLOAD_DIGESTS, "artifact_sha256", "sums_sha256", "baseline_setup_sha256")
DIGEST_FIELDS = (*BUILD_DIGEST_FIELDS, "release_minimum_sha256")
TRAILER = "Prismestra-Promotion-Draft-SHA256"


def matches(pattern, value):
    return isinstance(value, str) and re.fullmatch(pattern, value) is not None


def version_for_tag(tag):
    if not matches(STABLE_TAG, tag):
        raise ValueError("Expected a stable vMAJOR.MINOR.PATCH tag.")
    return installer_version(tag[1:] + ".0")


def utc_time(value):
    if not matches(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,7})?(?:Z|\+00:00)", value):
        raise ValueError("Expected an exact UTC timestamp.")
    # Keep 100 ns precision for PowerShell's seventh fractional digit.
    fraction = value.removesuffix("Z").removesuffix("+00:00")[20:]
    return datetime.fromisoformat(value), fraction.ljust(7, "0")[6]


def read_record(path, tag, commit, tag_object, baseline_hash, *, replay=False):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode)
            or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
        raise ValueError("Expected the protected record as a regular file.")
    with path.open("rb") as stream:
        data = stream.read((48 << 10) + 1)
    if len(data) > 48 << 10:
        raise ValueError("Promotion record exceeds the protected input size.")
    record = json_object(data.decode("utf-8"))
    schema = record.get("schema")
    if (set(record) != {"schema", "tag", "tag_object", "candidate", "approved_at"}
            or type(schema) is not int or schema not in RECORD_SCOPES):
        raise ValueError("Expected a sealed Stable promotion record with schema 2 or 3.")
    if ((record["tag"], record["tag_object"]) != (tag, tag_object)
            or not matches(OBJECT_ID, tag_object)):
        raise ValueError("The protected record must describe this exact stable tag and candidate.")
    validate_candidate(record["candidate"], tag, commit, baseline_hash,
                       schema=schema, approved_at=record["approved_at"], replay=replay)
    return record, data


def validate_candidate(candidate, tag, commit, baseline_hash, *, schema, approved_at, replay=False):
    if type(schema) is not int or schema not in RECORD_SCOPES:
        raise ValueError("Expected a Stable promotion record with schema 2 or 3.")
    digest_fields = BUILD_DIGEST_FIELDS if schema == BUILD_SCHEMA else DIGEST_FIELDS
    pins = {"scope": RECORD_SCOPES[schema], "repository": REPOSITORY, "repository_id": REPOSITORY_ID,
            "workflow_path": WORKFLOW_PATH, "commit": commit, "installer_version": version_for_tag(tag)}
    if (not matches(OBJECT_ID, commit)
            or not isinstance(candidate, dict) or set(candidate) != {*pins, *ID_FIELDS, *TIME_FIELDS, *digest_fields}
            or any(candidate[field] != expected for field, expected in pins.items())):
        raise ValueError("The protected record must describe this exact stable tag and candidate.")
    for fields, pattern in ((ID_FIELDS, POSITIVE_ID), (digest_fields, SHA256)):
        for field in fields:
            if not matches(pattern, candidate[field]):
                raise ValueError(f"Missing exact candidate field: {field}.")
    if not replay and candidate["baseline_setup_sha256"] != baseline_hash:
        raise ValueError("The candidate baseline differs from the checkout upgrade pin.")
    build, job, verified, expires = (utc_time(candidate[field]) for field in TIME_FIELDS)
    approved = utc_time(approved_at)
    now = datetime.now(timezone.utc), "0"
    if not (build <= job <= verified < expires and verified <= approved <= now):
        raise ValueError("Promotion chronology does not bind the verified Stable candidate.")


def confirm_tag_binding(annotation, record, record_bytes, *, replay=False):
    message = annotation.get("message")
    if not isinstance(message, str):
        raise ValueError("The live annotated tag is missing its message.")
    body = re.split(r"(?m)^-----BEGIN (?:PGP|SSH) SIGNATURE-----\r?$", message, maxsplit=1)[0]
    pins = re.findall(rf"(?im)^[ \t]*{TRAILER}\b[^\r\n]*", body)
    if not pins and replay and record["schema"] == 2:
        return
    if len(pins) != 1 or not matches(rf"{TRAILER}: {SHA256}", pins[0]):
        raise ValueError(f"The annotated tag must contain one exact {TRAILER} pin.")
    suffix = f',"tag_object":"{record["tag_object"]}"}}'.encode("ascii")
    if not record_bytes.endswith(suffix):
        raise ValueError("The sealed promotion record must retain the exact approved draft and tag suffix.")
    if pins[0] != f"{TRAILER}: {hashlib.sha256(record_bytes.removesuffix(suffix) + b'}').hexdigest()}":
        raise ValueError("The annotated tag pins a different approved promotion draft.")
    approved, _ = utc_time(record["approved_at"])
    tagger, _ = utc_time(annotation.get("tagger", {}).get("date"))
    if tagger.replace(microsecond=0) < approved.replace(microsecond=0):
        raise ValueError("The release tag predates the approved promotion draft.")
