"""Bind a retained Stable candidate to completed jobs on an exact master push."""

from datetime import datetime, timezone

from stable_release_record import REPOSITORY, REPOSITORY_ID, WORKFLOW_PATH, utc_time


ROUTE = f"repos/{REPOSITORY}/actions"
QUICK = "Quick checks"
BUILD = "Build Windows Setup candidate"
RETAIN = "Retain verified release minimum"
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
    run_id, attempt, workflow_id, commit = (candidate[field] for field in ("run_id", "run_attempt", "workflow_id", "commit"))
    attempts = f"{ROUTE}/runs/{run_id}/attempts"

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
    for name in (QUICK, BUILD, *LIFECYCLE, RETAIN):
        row = one_named(rows, name)
        start, end = utc_time(row.get("started_at")), utc_time(row.get("completed_at"))
        job_attempt = row.get("run_attempt")
        if (not id_is(row.get("run_id"), run_id) or not positive_id(job_attempt) or job_attempt > int(attempt)
                or not positive_id(row.get("id")) or end < start
                or (row.get("head_sha"), row.get("head_branch"), row.get("status"), row.get("conclusion"))
                != (commit, "master", "completed", "success")):
            raise ValueError(f"Required release minimum job did not succeed in the pinned run: {name}.")
        if start < attempt_start or not id_is(job_attempt, attempt):
            if name == RETAIN or end > attempt_start:
                raise ValueError(f"Release minimum job must run in the pinned attempt: {name}.")
            inherited[name] = start
        jobs[name] = row
    if inherited:
        original = run if attempt == "1" else github.obj(f"{attempts}/1")
        if not pinned_attempt(original, "1"):
            raise ValueError("Could not authenticate the original release minimum run.")
        original_start = utc_time(original.get("run_started_at"))
        if original_start > attempt_start:
            raise ValueError("Could not authenticate the start of the original release minimum run.")
        for name, start in inherited.items():
            if start < original_start:
                raise ValueError(f"Inherited release minimum job started before the original run: {name}.")

    build_job, retain_job = jobs[BUILD], jobs[RETAIN]
    _, build_end = step(build_job, "Build the installer and lifecycle inputs")
    check_start, check_end = step(retain_job, "Verify tested bytes and release minimum")
    upload_start, upload_end = step(retain_job, "Archive the exact verified candidate")
    retain_start = utc_time(retain_job["started_at"])
    for name in LIFECYCLE:
        row = jobs[name]
        start, end = step(row, "Verify exact release installation")
        if (build_end > utc_time(row["started_at"]) or utc_time(build_job["completed_at"]) > start
                or utc_time(row["completed_at"]) > retain_start or end > check_start):
            raise ValueError(f"Release minimum timing does not follow build and precede retention: {name}.")
    if utc_time(jobs[QUICK]["completed_at"]) > retain_start or check_end > upload_start:
        raise ValueError("Release minimum retention must follow Quick checks and byte verification.")
    if not (id_is(retain_job["id"], candidate["candidate_job_id"])
            and retain_start == utc_time(candidate["candidate_job_started_at"])
            and utc_time(build_job["started_at"]) == utc_time(candidate["build_started_at"])):
        raise ValueError("The current archive provenance differs from the protected receipt.")

    artifact_id = candidate["artifact_id"]
    route = f"{ROUTE}/artifacts/{artifact_id}"
    artifact = github.obj(route)
    run = artifact.get("workflow_run", {})
    if (not id_is(artifact.get("id"), artifact_id) or not id_is(run.get("id"), run_id)
            or not id_is(run.get("repository_id"), REPOSITORY_ID) or not id_is(run.get("head_repository_id"), REPOSITORY_ID)
            or (artifact.get("name"), artifact.get("digest"), run.get("head_branch"), run.get("head_sha"))
            != (f'prismestra-minimum-candidate-{attempt}-{candidate["installer_version"]}',
                f'sha256:{candidate["artifact_sha256"]}', "master", commit)):
        raise ValueError("Artifact metadata does not match the pinned candidate in this run and attempt.")
    expires = utc_time(artifact.get("expires_at"))
    if artifact.get("expired") is not False or expires <= (datetime.now(timezone.utc), "0"):
        raise ValueError("Candidate artifact provenance has expired.")
    if not upload_start <= utc_time(artifact.get("created_at")) <= upload_end:
        raise ValueError("Candidate artifact was created outside the pinned attempt job.")
    return route, expires
