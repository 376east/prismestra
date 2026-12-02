"""Bind a retained Stable candidate to completed jobs on an exact master push."""

from datetime import datetime, timezone

from stable_release_record import (
    BUILD_SCOPE, OBJECT_ID, POSITIVE_ID, REPOSITORY, REPOSITORY_ID, SCOPE, WORKFLOW_PATH, matches, utc_time,
)
from verify_candidate import SHA256, installer_version


ROUTE = f"repos/{REPOSITORY}/actions"
QUICK = "Quick checks"
BUILD = "Build Windows Setup candidate"
RETAIN = "Retain verified release minimum"
RETAIN_BUILD = "Retain verified Stable build"
LIFECYCLE = tuple(f"Release minimum ({name})" for name in ("light-launch", "offline-launch", "stable-upgrade"))


def positive_id(value):
    return type(value) is int and value > 0


def id_is(value, expected):
    return positive_id(value) and str(value) == expected


def one_named(rows, name):
    found = [row for row in rows if isinstance(row, dict) and row.get("name") == name] if isinstance(rows, list) else []
    if len(found) != 1:
        raise ValueError(f"Expected exactly one completed candidate job or step: {name}.")
    return found[0]


def step(job, name):
    row = one_named(job.get("steps"), name)
    if (row.get("status"), row.get("conclusion")) != ("completed", "success"):
        raise ValueError(f"Required candidate step did not succeed in the pinned attempt: {name}.")
    start, end = utc_time(row.get("started_at")), utc_time(row.get("completed_at"))
    if not utc_time(job["started_at"]) <= start <= end <= utc_time(job["completed_at"]):
        raise ValueError(f"Candidate step times do not match the pinned job: {name}.")
    return start, end


def verify_provenance(github, candidate):
    scope = candidate["scope"]
    if scope not in (SCOPE, BUILD_SCOPE):
        raise ValueError("Expected a recognized Stable candidate scope.")
    route, fields = _discover_provenance(
        github, workflow_id=candidate["workflow_id"], run_id=candidate["run_id"],
        run_attempt=candidate["run_attempt"], commit=candidate["commit"], version=candidate["installer_version"],
        artifact_id=candidate["artifact_id"], artifact_sha256=candidate["artifact_sha256"], minimum=scope == SCOPE,
    )
    timestamps = ("candidate_job_started_at", "build_started_at")
    if scope == BUILD_SCOPE:
        timestamps += ("artifact_expires_at",)
    if (fields["candidate_job_id"] != candidate["candidate_job_id"]
            or any(utc_time(fields[field]) != utc_time(candidate[field]) for field in timestamps)):
        raise ValueError("The current archive provenance differs from the protected receipt.")
    return route, utc_time(fields["artifact_expires_at"])


def discover_provenance(github, *, workflow_id, run_id, run_attempt, commit, version, artifact_id, artifact_sha256):
    """Resolve the pinned Stable build and artifact for local approval."""
    return _discover_provenance(github, workflow_id=workflow_id, run_id=run_id, run_attempt=run_attempt,
                                commit=commit, version=version, artifact_id=artifact_id,
                                artifact_sha256=artifact_sha256, minimum=False)


def _discover_provenance(github, *, workflow_id, run_id, run_attempt, commit, version, artifact_id, artifact_sha256,
                         minimum):
    attempt = run_attempt
    if (not all(matches(POSITIVE_ID, value) for value in (workflow_id, run_id, attempt, artifact_id))
            or not matches(OBJECT_ID, commit) or not matches(SHA256, artifact_sha256)):
        raise ValueError("Expected exact Stable candidate provenance inputs.")
    installer_version(version)
    attempts = f"{ROUTE}/runs/{run_id}/attempts"
    retain = RETAIN if minimum else RETAIN_BUILD
    lifecycle = LIFECYCLE if minimum else ()

    def pinned_attempt(row, expected):
        return (id_is(row.get("id"), run_id) and id_is(row.get("run_attempt"), expected)
                and id_is(row.get("workflow_id"), workflow_id)
                and id_is(row.get("repository", {}).get("id"), REPOSITORY_ID)
                and id_is(row.get("head_repository", {}).get("id"), REPOSITORY_ID)
                and (row.get("path"), row.get("event"), row.get("head_branch"), row.get("head_sha"), row.get("status"))
                == (WORKFLOW_PATH, "push", "master", commit, "completed"))

    run = github.obj(f"{attempts}/{attempt}")
    if not pinned_attempt(run, attempt) or run.get("conclusion") != "success":
        raise ValueError("Expected the pinned successful Windows CI attempt from the exact master push.")
    attempt_start = utc_time(run.get("run_started_at"))
    rows = github.obj(f"{attempts}/{attempt}/jobs?per_page=100").get("jobs")
    jobs = {}
    inherited = {}
    for name in (QUICK, BUILD, *lifecycle, retain):
        row = one_named(rows, name)
        start, end = utc_time(row.get("started_at")), utc_time(row.get("completed_at"))
        job_attempt = row.get("run_attempt")
        if (not id_is(row.get("run_id"), run_id) or not positive_id(job_attempt) or job_attempt > int(attempt)
                or not positive_id(row.get("id")) or end < start
                or (row.get("head_sha"), row.get("head_branch"), row.get("status"), row.get("conclusion"))
                != (commit, "master", "completed", "success")):
            raise ValueError(f"Required candidate job did not succeed in the pinned run: {name}.")
        if start < attempt_start or not id_is(job_attempt, attempt):
            if name == retain or end > attempt_start:
                raise ValueError(f"Candidate job must run in the pinned attempt: {name}.")
            inherited[name] = start
        jobs[name] = row
    if inherited:
        original = run if attempt == "1" else github.obj(f"{attempts}/1")
        if not pinned_attempt(original, "1"):
            raise ValueError("Could not authenticate the original candidate run.")
        original_start = utc_time(original.get("run_started_at"))
        if original_start > attempt_start:
            raise ValueError("Could not authenticate the start of the original candidate run.")
        for name, start in inherited.items():
            if start < original_start:
                raise ValueError(f"Inherited candidate job started before the original run: {name}.")

    build_job, retain_job = jobs[BUILD], jobs[retain]
    _, build_end = step(build_job, "Build the installer and lifecycle inputs")
    check_name = "Verify tested bytes and release minimum" if minimum else "Verify published artifact bytes"
    check_start, check_end = step(retain_job, check_name)
    upload_start, upload_end = step(retain_job, "Archive the exact verified candidate")
    retain_start = utc_time(retain_job["started_at"])
    for name in lifecycle:
        row = jobs[name]
        start, end = step(row, "Verify exact release installation")
        if (build_end > utc_time(row["started_at"]) or utc_time(build_job["completed_at"]) > start
                or utc_time(row["completed_at"]) > retain_start or end > check_start):
            raise ValueError(f"Release minimum timing does not follow build and precede retention: {name}.")
    if (max(utc_time(jobs[QUICK]["completed_at"]), utc_time(build_job["completed_at"])) > retain_start
            or check_end > upload_start):
        raise ValueError("Candidate retention must follow Quick checks, the build and byte verification.")

    route = f"{ROUTE}/artifacts/{artifact_id}"
    artifact = github.obj(route)
    run = artifact.get("workflow_run", {})
    prefix = "prismestra-minimum-candidate" if minimum else "prismestra-stable-candidate"
    if (not id_is(artifact.get("id"), artifact_id) or not id_is(run.get("id"), run_id)
            or not id_is(run.get("repository_id"), REPOSITORY_ID) or not id_is(run.get("head_repository_id"), REPOSITORY_ID)
            or (artifact.get("name"), artifact.get("digest"), run.get("head_branch"), run.get("head_sha"))
            != (f"{prefix}-{attempt}-{version}", f"sha256:{artifact_sha256}", "master", commit)):
        raise ValueError("Artifact metadata does not match the pinned candidate in this run and attempt.")
    expires = utc_time(artifact.get("expires_at"))
    if artifact.get("expired") is not False or expires <= (datetime.now(timezone.utc), "0"):
        raise ValueError("Candidate artifact provenance has expired.")
    if not upload_start <= utc_time(artifact.get("created_at")) <= upload_end:
        raise ValueError("Candidate artifact was created outside the pinned attempt job.")
    return route, {"candidate_job_id": str(retain_job["id"]), "candidate_job_started_at": retain_job["started_at"],
                   "build_started_at": build_job["started_at"], "artifact_expires_at": artifact["expires_at"]}
