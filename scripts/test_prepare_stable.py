"""Exercise local Stable approval with a real Git tag and a synthetic retained archive."""

import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import prepare_stable as approve
from stable_candidate_provenance import BUILD, QUICK, RETAIN_BUILD, ROUTE
from stable_release_record import BUILD_SCHEMA, BUILD_SCOPE, REPOSITORY_ID, TRAILER, WORKFLOW_PATH, read_record
from test_promote_stable import fixture


TAG, VERSION = "v0.2.5", "0.2.5.0"
BASELINE_HASH = "b" * 64
RUN = f"{ROUTE}/runs/20/attempts/2"
JOBS = f"{RUN}/jobs?per_page=100"
ARTIFACT = f"{ROUTE}/artifacts/30"


class FixtureGitHub:
    def __init__(self, replies, archive):
        self.replies = replies
        self.archive = archive
        self.downloads = []

    def obj(self, route):
        return self.replies[route]

    def download_artifact(self, route, archive):
        self.downloads.append(route)
        archive.write_bytes(self.archive.read_bytes())


class LocalApproval(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.checkout = self.root / "checkout"
        self.checkout.mkdir()
        self.env = dict(os.environ)
        self.git("init", "--quiet")
        previous = self.checkout / approve.BASELINE
        previous.parent.mkdir(parents=True)
        previous.write_text(json.dumps({"version": "0.2.4.0", "sha256": BASELINE_HASH}), encoding="utf-8")
        self.git("add", approve.BASELINE)
        self.git("commit", "--quiet", "-m", "Exact Stable candidate")
        self.commit = self.git("rev-parse", "HEAD").strip()
        files, receipt = fixture.PromotionCandidate.package_fixture(
            self.commit, VERSION, b"fixture-light", b"fixture-offline", "a" * 64, "c" * 64,
        )
        self.archive = self.root / "retained.zip"
        with ZipFile(self.archive, "w") as archive:
            for name, data in files.items():
                archive.writestr(name, data)
        digest = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        self.args = argparse.Namespace(tag=TAG, commit=self.commit, workflow_id="10", run_id="20", run_attempt="2",
                                       artifact_id="30", artifact_sha256=digest, sums_sha256=receipt["sums_sha256"],
                                       output_directory=self.root / "prepared")
        start = datetime.now(timezone.utc) - timedelta(hours=2)

        def at(minutes):
            return (start + timedelta(minutes=minutes)).isoformat()

        def timed(start, end):
            return {"status": "completed", "conclusion": "success", "started_at": at(start), "completed_at": at(end)}

        def step(name, start, end):
            return timed(start, end) | {"name": name}

        def job(name, job_id, start, end, *steps):
            return timed(start, end) | {"name": name, "id": job_id, "run_id": 20, "run_attempt": 2,
                                        "head_sha": self.commit, "head_branch": "master", "steps": list(steps)}

        repository = {"id": int(REPOSITORY_ID)}
        self.replies = {
            RUN: {"id": 20, "run_attempt": 2, "workflow_id": 10, "path": WORKFLOW_PATH,
                  "repository": repository, "head_repository": repository, "event": "push", "head_branch": "master",
                  "head_sha": self.commit, "status": "completed", "conclusion": "success", "run_started_at": at(0)},
            JOBS: {"jobs": [
                job(QUICK, 21, 1, 2),
                job(BUILD, 22, 3, 5, step("Build the installer and lifecycle inputs", 3, 4)),
                job(RETAIN_BUILD, 23, 6, 12, step("Verify published artifact bytes", 7, 8),
                    step("Archive the exact verified candidate", 9, 11)),
            ]},
            ARTIFACT: {"id": 30, "name": f"prismestra-stable-candidate-2-{VERSION}", "digest": f"sha256:{digest}",
                       "expired": False, "created_at": at(10), "expires_at": at(2880),
                       "workflow_run": {"id": 20, "repository_id": int(REPOSITORY_ID),
                                        "head_repository_id": int(REPOSITORY_ID), "head_branch": "master",
                                        "head_sha": self.commit}},
        }
        self.github = FixtureGitHub(self.replies, self.archive)

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c",
             "commit.gpgsign=false", "-c", "tag.gpgsign=false", "-c",
             f"core.hooksPath={self.root / 'no-hooks'}", *args],
            cwd=self.checkout, env=self.env, text=True,
        )

    def prepare(self):
        with patch.object(approve, "GitHub", return_value=self.github):
            return approve.prepare(self.args, self.checkout, self.env)

    def draft(self):
        path, digest = self.prepare()
        return argparse.Namespace(approved_draft=path, approved_draft_sha256=digest,
                                  output_file=path.parent / "stable-promotion-record.json")

    def tag(self, digest):
        self.git("tag", "-a", TAG, self.commit, "-m", "Prismestra 0.2.5", "-m", f"{TRAILER}: {digest}")

    def test_prepare_and_seal_exact_bytes(self):
        args = self.draft()
        data = args.approved_draft.read_bytes()
        self.assertEqual(self.github.downloads, [ARTIFACT])
        self.assertEqual(hashlib.sha256(data).hexdigest(), args.approved_draft_sha256)
        self.assertEqual((args.approved_draft.parent / approve.ARCHIVE).read_bytes(), self.archive.read_bytes())
        self.assertTrue((args.approved_draft.parent / "candidate" / "SHA256SUMS.txt").is_file())
        self.tag(args.approved_draft_sha256)
        tag_object = self.git("rev-parse", f"refs/tags/{TAG}").strip()
        output = approve.seal(args, self.checkout, self.env)
        record, sealed = read_record(output, TAG, self.commit, tag_object, BASELINE_HASH)
        self.assertEqual(record["schema"], BUILD_SCHEMA)
        self.assertEqual(record["candidate"]["scope"], BUILD_SCOPE)
        self.assertEqual(record["candidate"]["run_attempt"], "2")
        self.assertEqual(record["candidate"]["candidate_job_id"], "23")
        self.assertEqual(sealed, data[:-1] + f',"tag_object":"{tag_object}"}}'.encode("ascii"))
        with self.assertRaises(FileExistsError):
            approve.seal(args, self.checkout, self.env)

    def test_rejects_artifact_from_another_attempt_before_download(self):
        self.replies[ARTIFACT]["name"] = f"prismestra-stable-candidate-1-{VERSION}"
        with self.assertRaisesRegex(ValueError, "metadata does not match"):
            self.prepare()
        self.assertEqual(self.github.downloads, [])
        self.assertFalse(self.args.output_directory.exists())

    def test_rejects_changed_archive_without_leaving_failed_draft(self):
        self.archive.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "ZIP SHA-256 differs"):
            self.prepare()
        self.assertFalse(self.args.output_directory.exists())
        self.assertEqual(list(self.root.glob("stable-prepare-*")), [])

    def test_seal_rejects_a_modified_approval(self):
        args = self.draft()
        self.tag(args.approved_draft_sha256)
        path = args.approved_draft
        path.write_bytes(path.read_bytes() + b"\n")
        with self.assertRaisesRegex(ValueError, "Approved draft SHA-256 differs"):
            approve.seal(args, self.checkout, self.env)
        self.assertFalse(args.output_file.exists())

    def test_seal_rejects_tag_with_different_approval_pin(self):
        args = self.draft()
        self.tag("0" * 64)
        with self.assertRaisesRegex(ValueError, "pins a different approved"):
            approve.seal(args, self.checkout, self.env)
        self.assertFalse(args.output_file.exists())

    def test_seal_rejects_changed_verified_archive(self):
        args = self.draft()
        self.tag(args.approved_draft_sha256)
        args.approved_draft.with_name(approve.ARCHIVE).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "ZIP SHA-256 differs"):
            approve.seal(args, self.checkout, self.env)
        self.assertFalse(args.output_file.exists())


if __name__ == "__main__":
    unittest.main()
