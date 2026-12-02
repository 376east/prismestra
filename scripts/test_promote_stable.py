"""Exercise protected Stable promotion with local Git and GitHub fixtures."""

from copy import deepcopy
from datetime import datetime, timedelta, timezone
from hashlib import sha256
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import promote_stable as release
import publish_stable as publisher
from stable_release_record import BUILD_SCHEMA, BUILD_SCOPE, SCOPE, TRAILER
from verify_candidate import RECEIPT, payload_names


COMMIT = "a" * 40
TAG_OBJECT = "d" * 40
REPO_ID = 1450402221
ATTEMPT_ROUTE = f"{publisher.ROUTE}/actions/runs/20/attempts/2"
JOBS_ROUTE = f"{ATTEMPT_ROUTE}/jobs?per_page=100"
ARTIFACT_ROUTE = f"{publisher.ROUTE}/actions/artifacts/30"


def package_fixture(commit, version, setup, offline, app_sha256, backend_sha256):
    setup_name = f"Prismestra-Setup-{version}-x64.exe"
    offline_name = f"Prismestra-Setup-Offline-{version}-x64.exe"
    sources_name = f"Prismestra-Sources-{version}.zip"
    manifest = {"product": "Prismestra", "commit": commit, "installer_version": version,
                "minimum_vc_runtime": "14.51.36247.0",
                "data_namespace": None, "app_sha256": app_sha256, "backend": {"sha256": backend_sha256}}
    files = {
        setup_name: setup,
        offline_name: offline,
        sources_name: b"sources-fixture",
        "install-manifest.json": json.dumps(manifest | {"prerequisites": {"webview2_bootstrapper": {}}}).encode(),
        "offline-install-manifest.json": json.dumps(manifest | {"prerequisites": {"webview2_x64": {}}}).encode(),
    }
    hashes = {name: sha256(data).hexdigest() for name, data in files.items()}
    sums = "".join(f"{digest}  {name}\n" for name, digest in hashes.items()).encode()
    build_receipt = {
        "commit": commit,
        "installer_version": version,
        "native_build_scope": ["app", "setup_helpers", "upgrade_route_probe", "openrgb_component"],
        "runner": {"image": "win22", "version": "20261122.1.0"},
        "rustc": "rustc 1.99.1\nhost: x86_64-pc-windows-msvc\nrelease: 1.99.1",
        "cargo": "cargo 1.99.1",
        "cargo_lock_sha256": "1" * 64,
        "msvc": {"toolset": "14.44.35207", "linker": r"C:\VC\bin\Hostx64\x64\link.exe", "linker_sha256": "2" * 64},
        "windows_sdk": {"version": "10.0.26100.0", "rc_sha256": "3" * 64, "kernel32_lib_sha256": "4" * 64},
        "inno": {"pinned_version": "6.7.4", "bootstrap_sha256": "5" * 64, "iscc_sha256": "6" * 64},
        "openrgb": {"origin": "current_runner", "cache_key": "7" * 64, "bundle_sha256": "8" * 64},
        "prerequisites_sha256": {"MicrosoftEdgeWebview2Setup.exe": "9" * 64},
        "sums_sha256": sha256(sums).hexdigest(),
        "executables_sha256": {"Prismestra.exe": manifest["app_sha256"],
                               setup_name: hashes[setup_name], offline_name: hashes[offline_name]},
        "install_manifests_sha256": {name: hashes[name] for name in
                                     ("install-manifest.json", "offline-install-manifest.json")},
        "sources_sha256": hashes[sources_name],
    }
    return files | {
        "SHA256SUMS.txt": sums, "build-receipt.json": json.dumps(build_receipt).encode(),
    }, build_receipt


def write_archive(files, archive):
    with ZipFile(archive, "w") as zipped:
        for name, data in files.items():
            zipped.writestr(name, data)
    return sha256(archive.read_bytes()).hexdigest()


def selective_retry_metadata(version, digest):
    """Model the retained historical artifact across two GitHub attempts."""
    now = datetime.now(timezone.utc)

    def at(minutes, seconds=0):
        return (now - timedelta(minutes=minutes, seconds=seconds)).isoformat()

    def step(name, started, completed):
        return {"name": name, "status": "completed", "conclusion": "success",
                "started_at": started, "completed_at": completed}

    def job(job_id, name, started, completed, *steps):
        return {"id": job_id, "name": name, "run_id": 20, "run_attempt": 2,
                "head_branch": "master", "head_sha": COMMIT, "status": "completed", "conclusion": "success",
                "started_at": started, "completed_at": completed, "steps": list(steps)}

    jobs = [
        job(121, "Quick checks", at(129), at(92)),
        job(122, "Full software checks", at(128), at(92)),
        job(123, "Build Windows Setup candidate", at(127), at(121),
            step("Build the installer and lifecycle inputs", at(127), at(124))),
        job(124, "Release minimum (light-launch)", at(121), at(92),
            step("Verify exact release installation", at(120), at(100))),
        job(125, "Release minimum (offline-launch)", at(90, 45), at(90, 10),
            step("Verify exact release installation", at(90, 40), at(90, 20))),
        job(126, "Release minimum (stable-upgrade)", at(121), at(92),
            step("Verify exact release installation", at(120), at(100))),
        job(30, "Retain verified release minimum", at(90), at(0),
            step("Verify tested bytes and release minimum", at(80), at(70)),
            step("Archive the exact verified candidate", at(65), at(55))),
    ]
    attempt = {"id": 20, "run_attempt": 2, "workflow_id": 10, "path": ".github/workflows/windows.yml",
               "repository": {"id": REPO_ID}, "head_repository": {"id": REPO_ID},
               "event": "push", "head_branch": "master", "head_sha": COMMIT,
               "status": "completed", "conclusion": "success", "run_started_at": at(91)}
    return {
        ATTEMPT_ROUTE: attempt,
        ATTEMPT_ROUTE.removesuffix("/2") + "/1": attempt | {"run_attempt": 1, "conclusion": "failure", "run_started_at": at(140)},
        JOBS_ROUTE: {"jobs": jobs},
        ARTIFACT_ROUTE: {
            "id": 30, "name": f"prismestra-minimum-candidate-2-{version}", "digest": f"sha256:{digest}",
            "expired": False, "expires_at": at(-7 * 24 * 60), "created_at": at(60),
            "workflow_run": {"id": 20, "repository_id": REPO_ID, "head_repository_id": REPO_ID,
                             "head_branch": "master", "head_sha": COMMIT},
        },
    }


class ProtectedPublish(unittest.TestCase):
    def test_checks_checkout_and_does_not_inherit_secret_inputs(self):
        with TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            workspace = root / "trusted"
            workspace.mkdir()
            env = {"GITHUB_WORKSPACE": str(workspace), "RUNNER_TEMP": str(root), "GITHUB_SHA": "a" * 40,
                   "RELEASE_TAG": "v1.2.3", "RELEASE_TAG_OBJECT": "b" * 40, "RELEASE_COMMIT": "c" * 40,
                   "PROMOTION_RECORD": '{"schema":3}', "USE_RESERVE": "true", "RESERVE_ARCHIVE_URL": "fixture",
                   "GH_TOKEN": "fixture-github"}

            def execute(command, *, cwd, env, check):
                self.assertTrue(check)
                self.assertNotIn("PROMOTION_RECORD", env)
                self.assertNotIn("RESERVE_ARCHIVE_URL", env)
                self.assertEqual(env["GH_TOKEN"], "fixture-github")

            def publish(checkout, clean_env, tag, commit, tag_object, record, reserve):
                self.assertEqual(checkout, record.parent / "checkout")
                self.assertEqual(record.read_bytes(), b'{"schema":3}')
                self.assertEqual((tag, commit, tag_object), (env["RELEASE_TAG"], env["RELEASE_COMMIT"], env["RELEASE_TAG_OBJECT"]))
                self.assertEqual(reserve, "fixture")
                self.assertNotIn("PROMOTION_RECORD", clean_env)
                self.assertNotIn("RESERVE_ARCHIVE_URL", clean_env)
                return "published fixture"

            with (patch.object(release.subprocess, "check_output",
                               side_effect=[env["GITHUB_SHA"], env["RELEASE_TAG_OBJECT"], env["RELEASE_COMMIT"]]) as git,
                  patch.object(release.subprocess, "run", side_effect=execute) as run,
                  patch.object(release, "promote_candidate", side_effect=publish) as publisher):
                self.assertEqual(release.promote(env), "published fixture")
                self.assertEqual(git.call_args.args[0][-1], "refs/tags/v1.2.3^{commit}")
                publisher.assert_called_once()
                self.assertEqual(run.call_count, 2)
                self.assertEqual(run.call_args.args[0][:4], ["git", "worktree", "remove", "--force"])

            with (patch.object(release.subprocess, "check_output", side_effect=[env["GITHUB_SHA"], "f" * 40]),
                  patch.object(release.subprocess, "run") as run):
                with self.assertRaisesRegex(ValueError, "tag differs"):
                    release.promote(env)
                run.assert_not_called()


class LocalGitHub:
    def __init__(self, replies, pin, tag, artifact):
        self.tag = tag
        self.previous = {"id": 4, "tag_name": "v" + pin["version"].removesuffix(".0"), "draft": False,
                         "prerelease": False, "assets": [{"name": pin["file"], "digest": f'sha256:{pin["sha256"]}',
                         "state": "uploaded", "browser_download_url": pin["source"], "size": pin["size"]}]}
        self.replies = replies
        self.artifact = artifact
        self.release = None
        self.changes = []
        self.downloads = 0
        self.interrupt_upload = False
        self.move_master = False
        self.move_tag_after_upload = False
        self.asset_sequence = 50

    def releases(self):
        return [self.previous] + ([deepcopy(self.release)] if self.release else [])

    def run(self, *args):
        assert args[:7] == ("release", "create", self.tag, "--repo", "github.com/376east/prismestra", "--verify-tag", "--draft")
        assert self.release is None
        self.changes.append("create")
        self.release = {"id": 13, "tag_name": self.tag, "draft": True, "prerelease": False,
                        "name": args[args.index("--title") + 1], "body": args[args.index("--notes") + 1],
                        "assets": [], "html_url": "https://example.invalid/release"}

    def download_artifact(self, route, archive):
        assert route == ARTIFACT_ROUTE
        self.downloads += 1
        archive.write_bytes(self.artifact.read_bytes())

    def obj(self, route, *args):
        if route == f"{publisher.RELEASES}/latest":
            return self.previous
        if route == f"{publisher.ROUTE}/git/ref/heads/master" and args and self.move_master:
            return {"object": {"sha": "f" * 40}}
        if route == f"{publisher.RELEASES}/13" and args:
            assert args == ("--method", "PATCH", "-F", "draft=false", "-F", "prerelease=false", "-f", "make_latest=true")
            self.changes.append("publish")
            self.release["draft"] = False
        if route in (f"{publisher.RELEASES}/13", f"{publisher.RELEASES}/tags/{self.tag}"):
            return deepcopy(self.release)
        if route.startswith(f"{publisher.RELEASES}/assets/"):
            assert args == ("--header", "Accept: application/vnd.github+json")
            asset_id = int(route.rsplit("/", 1)[1])
            return next(deepcopy(asset) for asset in self.release["assets"] if asset["id"] == asset_id)
        return self.replies[route]

    def api(self, route, *args):
        if args == ("--method", "DELETE"):
            self.changes.append("delete-starter")
            asset_id = int(route.rsplit("/", 1)[1])
            self.release["assets"] = [asset for asset in self.release["assets"] if asset["id"] != asset_id]
            return
        path = Path(args[args.index("--input") + 1])
        assert args[:2] == ("--method", "POST")
        assert route == f"https://uploads.github.com/{publisher.RELEASES}/13/assets?name={path.name}"
        assert args[-4:] == ("--header", "Content-Type: application/octet-stream", "--header", f"Content-Length: {path.stat().st_size}")
        self.changes.append(path.name)
        self.asset_sequence += 1
        asset = {"id": self.asset_sequence, "name": path.name, "state": "uploaded", "size": path.stat().st_size,
                 "digest": f"sha256:{sha256(path.read_bytes()).hexdigest()}"}
        if self.interrupt_upload:
            self.interrupt_upload = False
            self.release["assets"].append(asset | {"state": "starter", "size": 0, "digest": None})
            raise subprocess.CalledProcessError(1, args)
        self.release["assets"].append(asset)
        if self.move_tag_after_upload:
            self.replies[f"{publisher.ROUTE}/git/ref/tags/{self.tag}"] = {"object": {"sha": "f" * 40}}


class Publication(unittest.TestCase):
    def test_reserve_rejects_numeric_addresses_and_loopback_before_download(self):
        for host in ("127.0.0.1", "0x7f000001", "0x7f.0x0.0x0.0x1", "localhost.", "loopback"):
            with self.subTest(host=host), patch.object(publisher, "build_opener") as open_url:
                with self.assertRaisesRegex(ValueError, "protected direct HTTPS reserve URL"):
                    publisher.download_reserve(f"https://{host}/candidate.zip", Path("unused.zip"))
                open_url.assert_not_called()

    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.archive = self.root / "remote.zip"
        self.tag = "v100.1.0"
        self.version = "100.1.0.0"
        self.names = payload_names(self.version)
        setup, offline, _, light_manifest, offline_manifest = self.names
        files, receipt = package_fixture(COMMIT, self.version, b"setup", b"offline", "a" * 64, "b" * 64)
        pin = publisher.baseline()
        proof = {"commit": COMMIT, "installer_version": self.version, "baseline_setup_sha256": pin["sha256"],
                 "setup_sha256": receipt["executables_sha256"][setup], "offline_setup_sha256": receipt["executables_sha256"][offline],
                 "sources_sha256": receipt["sources_sha256"], "light_report_sha256": "1" * 64,
                 "offline_report_sha256": "2" * 64, "upgrade_report_sha256": "3" * 64}
        receipt["release_minimum"] = proof
        files[RECEIPT] = json.dumps(receipt, sort_keys=True).encode("utf-8")
        self.files, self.receipt = files, receipt
        digest = write_archive(files, self.archive)
        replies = selective_retry_metadata(self.version, digest)
        artifact = replies[ARTIFACT_ROUTE]
        jobs = {job["name"]: job for job in replies[JOBS_ROUTE]["jobs"]}
        retain = jobs["Retain verified release minimum"]
        approved = datetime.now(timezone.utc) - timedelta(seconds=2)
        candidate = {field: proof[field] for field in ("commit", "installer_version", "baseline_setup_sha256",
                                                        "setup_sha256", "offline_setup_sha256", "sources_sha256")}
        candidate.update(scope=SCOPE, repository=publisher.REPOSITORY, repository_id="1450402221",
                         workflow_path=".github/workflows/windows.yml", workflow_id="10", run_id="20", run_attempt="2",
                         candidate_job_id=str(retain["id"]), artifact_id="30", artifact_sha256=digest,
                         candidate_job_started_at=retain["started_at"],
                         build_started_at=jobs["Build Windows Setup candidate"]["started_at"], verified_at=approved.isoformat(),
                         artifact_expires_at=artifact["expires_at"], sums_sha256=receipt["sums_sha256"],
                         app_sha256="a" * 64, backend_sha256="b" * 64,
                         build_receipt_sha256=sha256(files[RECEIPT]).hexdigest(),
                         install_manifest_sha256=receipt["install_manifests_sha256"][light_manifest],
                         offline_install_manifest_sha256=receipt["install_manifests_sha256"][offline_manifest],
                         release_minimum_sha256=sha256(json.dumps(proof, separators=(",", ":")).encode()).hexdigest())
        self.candidate = candidate
        self.schema = 2
        self.approved = approved.isoformat()
        replies.update({
            f"{publisher.ROUTE}/git/ref/tags/{self.tag}": {"object": {"sha": TAG_OBJECT}},
            f"{publisher.ROUTE}/git/ref/heads/master": {"object": {"sha": COMMIT}},
            f"{publisher.ROUTE}/actions/workflows/windows.yml/runs?branch=master&event=push&head_sha={COMMIT}&per_page=1":
                {"workflow_runs": [{"conclusion": "success"}]},
        })
        self.github = LocalGitHub(replies, pin, self.tag, self.archive)
        self.seal()

    def seal(self):
        record = {"schema": self.schema, "tag": self.tag, "candidate": self.candidate, "approved_at": self.approved}
        draft = json.dumps(record, separators=(",", ":")).encode()
        self.record_bytes = json.dumps(record | {"tag_object": TAG_OBJECT}, separators=(",", ":")).encode()
        self.github.replies[f"{publisher.ROUTE}/git/tags/{TAG_OBJECT}"] = {
            "sha": TAG_OBJECT, "message": f"Fixture\n\n{TRAILER}: {sha256(draft).hexdigest()}\n",
            "object": {"type": "commit", "sha": COMMIT}, "tagger": {"date": self.approved},
        }

    def use_build_only(self, *, change_receipt=True):
        self.schema = BUILD_SCHEMA
        self.candidate["scope"] = BUILD_SCOPE
        del self.candidate["release_minimum_sha256"]
        rows = self.github.replies[JOBS_ROUTE]["jobs"]
        rows[:] = [row for row in rows if not row["name"].startswith("Release minimum (")]
        retain = next(row for row in rows if row["name"] == "Retain verified release minimum")
        retain["name"] = "Retain verified Stable build"
        find = next(row for row in retain["steps"] if row["name"] == "Verify tested bytes and release minimum")
        find["name"] = "Verify published artifact bytes"
        if change_receipt:
            del self.receipt["release_minimum"]
            data = self.files[RECEIPT] = json.dumps(self.receipt, sort_keys=True).encode("utf-8")
            self.candidate["build_receipt_sha256"] = sha256(data).hexdigest()
            self.candidate["artifact_sha256"] = write_archive(self.files, self.archive)
        artifact = self.github.replies[ARTIFACT_ROUTE]
        artifact.update(name=f"prismestra-stable-candidate-2-{self.version}",
                        digest=f'sha256:{self.candidate["artifact_sha256"]}')
        self.seal()

    def publish(self, url=""):
        # Each invocation uses the private scratch directory that the dispatcher normally provides.
        with TemporaryDirectory(dir=self.root) as scratch:
            record = Path(scratch) / "promotion-record.json"
            record.write_bytes(self.record_bytes)
            def git(args, **kwargs):
                if args[1] == "cat-file":
                    return "tag\n"
                self.assertEqual(args[1:], ["rev-parse", f"refs/tags/{self.tag}", f"refs/tags/{self.tag}^{{commit}}", "HEAD"])
                return "\n".join((TAG_OBJECT, COMMIT, COMMIT)) + "\n"

            def reserve(url, path):
                self.assertEqual(url, "https://reserve.example.invalid/candidate.zip")
                path.write_bytes(self.archive.read_bytes())

            with (patch.object(publisher, "GitHub", return_value=self.github),
                  patch.object(publisher.subprocess, "check_output", side_effect=git),
                  patch.object(publisher, "download_reserve", side_effect=reserve)):
                return publisher.promote_candidate(self.root, {}, self.tag, COMMIT, TAG_OBJECT, record, url)

    def test_selective_retry_publish_then_read_only_replay(self):
        self.assertEqual(self.publish(), self.github.release["html_url"])
        self.assertEqual(self.github.changes, ["create", *sorted(self.names[:3]), "publish"])
        self.assertEqual(self.github.downloads, 1)
        self.archive.unlink()
        self.github.changes.clear()
        self.assertEqual(self.publish("unused reserve"), self.github.release["html_url"])
        self.assertEqual(self.github.downloads, 1)
        self.assertEqual(self.github.changes, [])
        self.github.release["assets"][0]["digest"] = "sha256:" + "0" * 64
        with self.assertRaisesRegex(ValueError, "Published release asset does not match"):
            self.publish()

    def test_build_only_selective_retry_then_tag_bound_read_only_replay(self):
        self.use_build_only()
        self.assertEqual(self.publish(), self.github.release["html_url"])
        self.assertEqual(self.github.changes, ["create", *sorted(self.names[:3]), "publish"])
        self.assertEqual(self.github.downloads, 1)
        self.archive.unlink()
        self.github.changes.clear()
        self.assertEqual(self.publish(), self.github.release["html_url"])
        self.assertEqual(self.github.changes, [])
        self.assertEqual(self.github.downloads, 1)
        self.github.replies[f"{publisher.ROUTE}/git/tags/{TAG_OBJECT}"]["message"] = "Unpinned annotation"
        with self.assertRaisesRegex(ValueError, "annotated tag must contain"):
            self.publish()

    def test_build_only_rejects_changed_run_and_archive_provenance(self):
        self.use_build_only()
        artifact = self.github.replies[ARTIFACT_ROUTE]
        name, expires = artifact["name"], artifact["expires_at"]
        with patch.dict(artifact, name=name.replace("-2-", "-1-")):
            with self.assertRaisesRegex(ValueError, "Artifact metadata does not match"):
                self.publish()
        with patch.dict(artifact, expires_at=(datetime.fromisoformat(expires) + timedelta(days=1)).isoformat()):
            with self.assertRaisesRegex(ValueError, "provenance differs from the protected receipt"):
                self.publish()
        retain = next(row for row in self.github.replies[JOBS_ROUTE]["jobs"]
                      if row["name"] == "Retain verified Stable build")
        retain["started_at"] = self.candidate["build_started_at"]
        with self.assertRaisesRegex(ValueError, "Candidate job must run in the pinned attempt"):
            self.publish()
        self.assertEqual(self.github.downloads, 0)
        self.assertEqual(self.github.changes, [])

    def test_build_only_rejects_historical_fields_in_approval_or_reserved_zip(self):
        self.use_build_only(change_receipt=False)
        self.candidate["release_minimum_sha256"] = "1" * 64
        self.seal()
        with self.assertRaisesRegex(ValueError, "exact stable tag and candidate"):
            self.publish()
        del self.candidate["release_minimum_sha256"]
        self.seal()
        with self.assertRaisesRegex(ValueError, "Stable build receipt contains release minimum evidence"):
            self.publish("https://reserve.example.invalid/candidate.zip")
        self.assertEqual(self.github.downloads, 0)
        self.assertEqual(self.github.changes, [])

    def test_build_only_reserve_after_artifact_expiry(self):
        self.use_build_only()
        now = datetime.now(timezone.utc)
        expires = (now - timedelta(minutes=1)).isoformat()
        self.candidate.update(artifact_expires_at=expires, verified_at=(now - timedelta(minutes=2)).isoformat())
        self.github.replies[ARTIFACT_ROUTE].update(expired=True, expires_at=expires)
        self.seal()
        self.assertEqual(self.publish("https://reserve.example.invalid/candidate.zip"), self.github.release["html_url"])
        self.assertEqual(self.github.changes, ["create", *sorted(self.names[:3]), "publish"])
        self.assertEqual(self.github.downloads, 0)

    def test_historical_schema_still_requires_install_job_and_verified_reports(self):
        rows = self.github.replies[JOBS_ROUTE]
        jobs = [row for row in rows["jobs"] if row["name"] != "Release minimum (stable-upgrade)"]
        with patch.dict(rows, jobs=jobs):
            with self.assertRaisesRegex(ValueError, r"Release minimum \(stable-upgrade\)"):
                self.publish()
        self.candidate["release_minimum_sha256"] = "0" * 64
        self.seal()
        with self.assertRaisesRegex(ValueError, "Release minimum evidence in the candidate archive differs"):
            self.publish()
        self.assertEqual(self.github.changes, [])

    def test_resume_empty_draft_starter_from_reserved_zip(self):
        self.github.interrupt_upload = True
        with self.assertRaises(subprocess.CalledProcessError):
            self.publish()
        self.assertEqual(self.github.changes, ["create", sorted(self.names[:3])[0]])
        self.assertEqual(self.github.release["assets"][0]["state"], "starter")
        self.github.changes.clear()
        self.assertEqual(self.publish("https://reserve.example.invalid/candidate.zip"), self.github.release["html_url"])
        self.assertEqual(self.github.changes, ["delete-starter", *sorted(self.names[:3]), "publish"])
        self.assertEqual(self.github.downloads, 1)

    def test_master_change_blocks_final_publication(self):
        self.github.move_master = True
        with self.assertRaisesRegex(ValueError, "master ref changed"):
            self.publish()
        self.assertTrue(self.github.release["draft"])
        self.assertEqual(self.github.changes, ["create", *sorted(self.names[:3])])

    def test_tag_change_between_uploads_leaves_verified_asset_in_draft(self):
        self.github.move_tag_after_upload = True
        with self.assertRaisesRegex(ValueError, "live release tag differs"):
            self.publish()
        self.assertTrue(self.github.release["draft"])
        self.assertEqual(self.github.changes, ["create", sorted(self.names[:3])[0]])

    def test_invalid_provenance_or_bytes_never_mutate_release(self):
        artifact = self.github.replies[ARTIFACT_ROUTE]
        artifact["expired"] = True
        with self.assertRaisesRegex(ValueError, "expired"):
            self.publish()
        self.assertEqual(self.github.downloads, 0)
        artifact["expired"] = False
        self.candidate["setup_sha256"] = "0" * 64
        self.seal()
        with self.assertRaisesRegex(ValueError, "payload differs"):
            self.publish()
        self.assertEqual(self.github.changes, [])

    def test_mismatched_pin_and_bad_live_baseline_never_mutate_release(self):
        annotation = self.github.replies[f"{publisher.ROUTE}/git/tags/{TAG_OBJECT}"]
        message = annotation["message"]
        annotation["message"] = f"{TRAILER}: {'0' * 64}"
        with self.assertRaisesRegex(ValueError, "different approved promotion draft"):
            self.publish()
        annotation["message"] = message
        self.github.previous["assets"][0]["digest"] = "sha256:" + "0" * 64
        with self.assertRaisesRegex(ValueError, "live stable upgrade baseline changed"):
            self.publish()
        self.assertEqual(self.github.changes, [])


if __name__ == "__main__":
    unittest.main()
