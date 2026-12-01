"""Verify candidate promotion evidence with local GitHub CLI fixtures."""

from copy import deepcopy
from datetime import datetime, timedelta, timezone
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile


VERIFIER = Path(__file__).with_name("verify_promotion_candidate.ps1")
RECORD_VERIFIER = Path(__file__).with_name("verify_promotion_record.ps1")
RECORD_PREPARER = Path(__file__).with_name("prepare_promotion_record.ps1")
CLIENT_SETUP_FIXTURES = Path(__file__).with_name("test_client_setup_evidence.ps1")
PUBLISHER = Path(__file__).with_name("publish_release.ps1")
PROMOTER = Path(__file__).with_name("publish_promoted_candidate.ps1")
COMMIT = "a" * 40
TAG_OBJECT = "d" * 40
DRAFT_PIN = "Prismestra-Promotion-Draft-SHA256"
VERSION = "0.2.2.0"
RECOVERY_VERSION = "0.2.2.1"
RECOVERY_COMMIT = "e" * 40
REPO = "repos/376east/prismestra"
ATTEMPT_ROUTE = f"{REPO}/actions/runs/20/attempts/2"
JOBS_ROUTE = f"{ATTEMPT_ROUTE}/jobs?per_page=100"
ARTIFACT_ROUTE = f"{REPO}/actions/artifacts/30"
RECOVERY_RUN_ID = "120"
RECOVERY_RUN_ATTEMPT = "3"
RECOVERY_ARTIFACT_ID = "130"
RECOVERY_BRANCH = "recovery/windows"
RECOVERY_ATTEMPT_ROUTE = f"{REPO}/actions/runs/{RECOVERY_RUN_ID}/attempts/{RECOVERY_RUN_ATTEMPT}"
RECOVERY_JOBS_ROUTE = f"{RECOVERY_ATTEMPT_ROUTE}/jobs?per_page=100"
RECOVERY_ARTIFACT_ROUTE = f"{REPO}/actions/artifacts/{RECOVERY_ARTIFACT_ID}"
RECOVERY_PROVENANCE_FIELDS = ("run_id", "run_attempt", "artifact_id", "head_branch")
REPO_ID = 1450402221
PHYSICAL_OBSERVATIONS = {
    "direct-before-sdk-find-and-apply": (
        "direct_output_visible_before_find", "find_preserved_direct_owner",
        "apply_preserved_direct_owner", "independent_output_continued",
    ),
    "sdk-before-direct-retirement-and-restart": (
        "sdk_output_visible_before_handoff", "direct_blocked_until_sdk_retired",
        "direct_blocked_after_restart_with_sdk_retirement_pending", "direct_output_visible_after_verified_retirement",
    ),
    "pending-handoff-cancel-and-timeout": (
        "cancel_preserved_previous_owner", "timeout_preserved_previous_owner", "independent_output_continued",
    ),
    "same-dimm-two-paths": (
        "same_physical_dimm_identified_independently", "one_writer_enforced", "dimm_output_visible", "cooling_unchanged",
    ),
    "supported-openrgb-reconnect": (
        "output_unavailable_during_disconnect", "same_physical_controller_verified_after_reconnect",
        "layout_verified_after_reconnect", "output_visible_after_reconnect",
    ),
    "physical-output-after-sign-in": (
        "normal_sign_in_started_resident", "saved_scene_visible_without_opening_editor", "cooling_unchanged",
    ),
}


@unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell 7.4 or newer")
class PromotionCandidate(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.archive = self.root / "remote.zip"
        self.output = self.root / "evidence"
        self.setup = b"light-fixture"
        self.setup_name = f"Prismestra-Setup-{VERSION}-x64.exe"
        digest = self.write_candidate_fixture(COMMIT)
        now = datetime.now(timezone.utc)
        jobs = ("Quick checks", "Full software checks", "Build Windows Setup candidate",
                "Windows lifecycle (offline-setup)", "Windows lifecycle (standard-user)",
                "Windows lifecycle (first-scene-one-ddp)", "Windows lifecycle (first-scene-two-ddp)",
                "Windows lifecycle (stable-upgrade)", "Windows lifecycle (upgrade-fixtures)",
                "Retain verified Windows candidate")

        def step(name, started_minutes_ago, completed_minutes_ago):
            return {
                "name": name, "status": "completed", "conclusion": "success",
                "started_at": (now - timedelta(minutes=started_minutes_ago)).isoformat(),
                "completed_at": (now - timedelta(minutes=completed_minutes_ago)).isoformat(),
            }

        steps = {
            "Build Windows Setup candidate": [
                step("Build the installer and lifecycle inputs", 127, 124),
                step("Self-test the staged Prismestra GUI", 124, 122),
            ],
            "Windows lifecycle (offline-setup)": [
                step("Verify Offline Setup and uninstall without a pending restart", 120, 100),
            ],
            "Windows lifecycle (stable-upgrade)": [
                step("Verify interrupted Stable update recovery and pinned runtime repair", 120, 100),
            ],
            "Retain verified Windows candidate": [
                step("Verify the tested bytes", 80, 70),
                step("Archive the exact verified candidate", 65, 55),
            ],
        }
        job_start = {job: 121 for job in jobs if job.startswith("Windows lifecycle (")}
        job_start["Retain verified Windows candidate"] = 90
        self.replies = {
            ATTEMPT_ROUTE: {
                "id": 20, "run_attempt": 2, "workflow_id": 10, "path": ".github/workflows/windows.yml",
                "repository": {"id": REPO_ID}, "head_repository": {"id": REPO_ID},
                "event": "workflow_dispatch", "head_branch": "master", "head_sha": COMMIT,
                "status": "completed", "conclusion": "success",
                "run_started_at": (now - timedelta(minutes=140)).isoformat(),
            },
            JOBS_ROUTE: {"jobs": [{
                "id": 21 + index, "name": job, "run_id": 20, "run_attempt": 2,
                "status": "completed", "conclusion": "success",
                "started_at": (now - timedelta(minutes=job_start.get(job, 120 + len(jobs) - index))).isoformat(),
                "completed_at": now.isoformat(),
                "steps": steps.get(job, []),
            } for index, job in enumerate(jobs)]},
            ARTIFACT_ROUTE: {
                "id": 30, "name": f"prismestra-promotion-candidate-2-{VERSION}", "digest": f"sha256:{digest}",
                "expired": False, "expires_at": (now + timedelta(days=7)).isoformat(),
                "created_at": (now - timedelta(hours=1)).isoformat(),
                "workflow_run": {"id": 20, "repository_id": REPO_ID, "head_repository_id": REPO_ID,
                                 "head_branch": "master", "head_sha": COMMIT},
            },
        }
        self.inputs = {
            "WorkflowId": "10", "RunId": "20", "RunAttempt": "2", "ArtifactId": "30",
            "ArtifactSha256": digest, "Commit": COMMIT, "InstallerVersion": VERSION,
            "SumsSha256": self.build_receipt["sums_sha256"], "OutputDirectory": str(self.output),
        }
        self.recovery_archive = self.root / "recovery.zip"
        self.recovery_files, recovery_build = self.package_fixture(
            RECOVERY_COMMIT, RECOVERY_VERSION, b"recovery-light-fixture", b"recovery-offline-fixture",
            "f" * 64, "a" * 64,
        )
        self.recovery_pins = {
            "setup_sha256": recovery_build["executables_sha256"][f"Prismestra-Setup-{RECOVERY_VERSION}-x64.exe"],
            "manifest_sha256": recovery_build["install_manifests_sha256"]["install-manifest.json"],
            "app_sha256": recovery_build["executables_sha256"]["Prismestra.exe"],
            "backend_sha256": "a" * 64,
            "commit": RECOVERY_COMMIT,
            "installer_version": RECOVERY_VERSION,
            "artifact_sha256": self.write_archive(self.recovery_files, self.recovery_archive),
            "sums_sha256": recovery_build["sums_sha256"],
            "run_id": RECOVERY_RUN_ID,
            "run_attempt": RECOVERY_RUN_ATTEMPT,
            "artifact_id": RECOVERY_ARTIFACT_ID,
            "head_branch": RECOVERY_BRANCH,
        }
        self.replies[RECOVERY_ATTEMPT_ROUTE] = self.replies[ATTEMPT_ROUTE] | {
            "id": int(RECOVERY_RUN_ID), "run_attempt": int(RECOVERY_RUN_ATTEMPT),
            "head_branch": RECOVERY_BRANCH, "head_sha": RECOVERY_COMMIT,
        }
        self.replies[RECOVERY_JOBS_ROUTE] = {"jobs": [
            job | {"id": job["id"] + 100, "run_id": int(RECOVERY_RUN_ID), "run_attempt": int(RECOVERY_RUN_ATTEMPT)}
            for job in deepcopy(self.replies[JOBS_ROUTE]["jobs"])
        ]}
        self.replies[RECOVERY_ARTIFACT_ROUTE] = self.replies[ARTIFACT_ROUTE] | {
            "id": int(RECOVERY_ARTIFACT_ID),
            "name": f"prismestra-verified-candidate-{RECOVERY_RUN_ATTEMPT}",
            "digest": f"sha256:{self.recovery_pins['artifact_sha256']}",
            "workflow_run": self.replies[ARTIFACT_ROUTE]["workflow_run"] | {
                "id": int(RECOVERY_RUN_ID), "head_branch": RECOVERY_BRANCH, "head_sha": RECOVERY_COMMIT,
            },
        }
        stub = self.root / "github_fixture.py"
        stub.write_text(
            "import json, os, sys\n"
            "from pathlib import Path\n"
            "assert sys.argv[1:6] == ['api', '--hostname', 'github.com', '--method', 'GET']\n"
            "route = sys.argv[6]\n"
            "if route.endswith('/zip'):\n"
            "    assert os.environ['PROMOTION_METADATA_ONLY'] == '0', 'unexpected archive download'\n"
            f"    archives = {{'{ARTIFACT_ROUTE}/zip': 'PROMOTION_ARCHIVE', "
            f"'{RECOVERY_ARTIFACT_ROUTE}/zip': 'PROMOTION_RECOVERY_ARCHIVE'}}\n"
            "    sys.stdout.buffer.write(Path(os.environ[archives[route]]).read_bytes())\n"
            "else:\n"
            "    print(json.dumps(json.loads(Path(os.environ['PROMOTION_REPLIES']).read_text())[route]))\n",
            encoding="utf-8",
        )
        if os.name == "nt":
            (self.root / "gh.cmd").write_text(f'@"{sys.executable}" "{stub}" %*\n', encoding="utf-8")
        else:
            wrapper = self.root / "gh"
            wrapper.write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(stub))} "$@"\n')
            wrapper.chmod(0o700)

    def write_candidate_fixture(self, commit):
        self.archive_files, self.build_receipt = self.package_fixture(
            commit, VERSION, self.setup, b"offline-fixture", "b" * 64, "c" * 64,
        )
        return self.write_archive(self.archive_files)

    @staticmethod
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

    def write_archive(self, files, archive=None):
        archive = self.archive if archive is None else archive
        with ZipFile(archive, "w") as zipped:
            for name, data in files.items():
                zipped.writestr(name, data)
        return sha256(archive.read_bytes()).hexdigest()

    def github_env(self, replies=None, *, metadata_only=False):
        replies_path = self.root / "replies.json"
        replies_path.write_text(json.dumps(replies if replies is not None else self.replies))
        return {
            **os.environ, "PATH": f"{self.root}{os.pathsep}{os.environ['PATH']}",
            "PROMOTION_REPLIES": str(replies_path), "PROMOTION_ARCHIVE": str(self.archive),
            "PROMOTION_RECOVERY_ARCHIVE": str(self.recovery_archive),
            "PROMOTION_METADATA_ONLY": "1" if metadata_only else "0",
        }

    def verify(self, replies=None, *switches, **inputs):
        command = ["pwsh", "-NoProfile", "-NonInteractive", "-File", str(VERIFIER), *switches]
        for key, value in (self.inputs | inputs).items():
            command.extend((f"-{key}", value))
        return subprocess.run(command, capture_output=True, text=True, timeout=30, env=self.github_env(replies))

    def verify_recovery(self, replies=None, **inputs):
        pins = self.recovery_pins
        defaults = {
            "RunId": pins["run_id"], "RunAttempt": pins["run_attempt"], "ArtifactId": pins["artifact_id"],
            "ArtifactSha256": pins["artifact_sha256"], "Commit": pins["commit"],
            "InstallerVersion": pins["installer_version"], "SumsSha256": pins["sums_sha256"],
            "HeadBranch": pins["head_branch"],
        }
        return self.verify(replies, "-ForRecovery", **(defaults | inputs))

    def assert_rejected(self, result, error):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(error, result.stderr)
        self.assertFalse(self.output.exists())

    def release_minimum_fixture(self):
        replies = deepcopy(self.replies)
        replies[ATTEMPT_ROUTE]["event"] = "push"
        replies[ARTIFACT_ROUTE]["name"] = f"prismestra-minimum-candidate-2-{VERSION}"
        jobs = replies[JOBS_ROUTE]["jobs"]
        jobs[2]["steps"] = jobs[2]["steps"][:1]
        scenarios = ("light-launch", "offline-launch", "stable-upgrade")
        for job, scenario in zip(jobs[3:6], scenarios):
            job["name"] = f"Release minimum ({scenario})"
            job["steps"] = [jobs[3]["steps"][0] | {"name": "Verify exact release installation"}]
        jobs[-1]["name"] = "Retain verified release minimum"
        jobs[-1]["steps"][0]["name"] = "Verify tested bytes and release minimum"
        replies[JOBS_ROUTE]["jobs"] = jobs[:6] + jobs[-1:]
        for job in replies[JOBS_ROUTE]["jobs"]:
            job.update(head_branch="master", head_sha=COMMIT)
        for job in jobs[:6]:
            job["completed_at"] = jobs[-1]["started_at"]
        jobs[2]["completed_at"] = jobs[3]["started_at"]
        pin = json.loads(VERIFIER.with_name("stable-upgrade-baseline.lock.json").read_text())
        return replies, {
            "commit": COMMIT, "installer_version": VERSION, "baseline_setup_sha256": pin["sha256"],
            "setup_sha256": self.build_receipt["executables_sha256"][self.setup_name],
            "offline_setup_sha256": self.build_receipt["executables_sha256"][f"Prismestra-Setup-Offline-{VERSION}-x64.exe"],
            "sources_sha256": self.build_receipt["sources_sha256"],
            "light_report_sha256": "1" * 64, "offline_report_sha256": "2" * 64, "upgrade_report_sha256": "3" * 64,
        }

    def verify_release_minimum(self, replies, proof):
        receipt = self.build_receipt.copy()
        if proof is not None:
            receipt["release_minimum"] = proof
        # Change proof field order to exercise canonical receipt hashing.
        document = json.dumps(receipt, sort_keys=True).encode()
        digest = self.write_archive(self.archive_files | {"build-receipt.json": document})
        replies[ARTIFACT_ROUTE]["digest"] = f"sha256:{digest}"
        return self.verify(replies, "-ReleaseMinimum", ArtifactSha256=digest)

    def test_record_release_minimum_binds_installer_and_upgrade_reports(self):
        pin = json.loads(VERIFIER.with_name("stable-upgrade-baseline.lock.json").read_text())
        major, minor, patch, _ = map(int, pin["version"].split("."))
        version = f"{major}.{minor}.{patch + 1}.0"
        files, build = self.package_fixture(COMMIT, version, self.setup, b"offline-fixture", "b" * 64, "c" * 64)
        candidate = self.root / "built"
        candidate.mkdir()
        for name, data in files.items():
            (candidate / name).write_bytes(data)

        light = {
            "commit": COMMIT, "installer_version": version,
            "installer_sha256": build["executables_sha256"][f"Prismestra-Setup-{version}-x64.exe"],
            "manifest_sha256": build["install_manifests_sha256"]["install-manifest.json"],
            "standard_user": True, "automatic_setup": True,
            "first_run": {"native_outputs": True, "phase": "discovered"},
            "resident_shell": "process_drained_by_shutdown",
        }
        offline = light | {
            "installer_sha256": build["executables_sha256"][f"Prismestra-Setup-Offline-{version}-x64.exe"],
            "manifest_sha256": build["install_manifests_sha256"]["offline-install-manifest.json"],
        }
        saved = {"profile.json": "a" * 64, "state/lighting-local.json": "b" * 64}
        upgrade = {key: light[key] for key in ("commit", "installer_version", "installer_sha256", "manifest_sha256")} | {
            "scope": "release_minimum_upgrade", "result": "passed", "upgrade_verified": True,
            "previous": {"installer_sha256": pin["sha256"]},
            "saved_data_before": saved, "saved_data_after": saved,
        }
        command = ["pwsh", "-NoProfile", "-NonInteractive", "-File",
                   str(VERIFIER.with_name("record_release_minimum.ps1")), "-Directory", str(candidate),
                   "-Commit", COMMIT, "-SumsSha256", build["sums_sha256"]]
        paths = {}
        for name, report in (("Light", light), ("Offline", offline), ("Upgrade", upgrade)):
            path = self.root / f"{name}.json"
            path.write_text(json.dumps(report))
            paths[name] = path
            command += [f"-{name}Report", str(path)]

        receipt = candidate / "build-receipt.json"
        for name, replaced, error in (
            ("Offline", light, "exact tested installer"),
            ("Upgrade", upgrade | {"saved_data_after": saved | {"state/lighting-local.json": "e" * 64}},
             "The upgrade did not preserve state/lighting-local.json"),
        ):
            with self.subTest(report=name):
                original = paths[name].read_bytes()
                paths[name].write_text(json.dumps(replaced))
                result = subprocess.run(command, capture_output=True, text=True, timeout=30)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(error, result.stderr)
                self.assertEqual(receipt.read_bytes(), files[receipt.name])
                paths[name].write_bytes(original)

        result = subprocess.run(command, capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        recorded = json.loads(receipt.read_bytes())
        proof = recorded.pop("release_minimum")
        self.assertEqual(recorded, build)
        self.assertEqual(proof["baseline_setup_sha256"], pin["sha256"])
        self.assertEqual(proof["setup_sha256"], light["installer_sha256"])
        self.assertEqual(proof["offline_setup_sha256"], offline["installer_sha256"])
        self.assertEqual(proof["sources_sha256"], build["sources_sha256"])
        for name, path in paths.items():
            self.assertEqual(proof[f"{name.lower()}_report_sha256"], sha256(path.read_bytes()).hexdigest())

    def test_release_minimum_accepts_exact_candidate_without_full_software(self):
        replies, proof = self.release_minimum_fixture()
        software = next(job for job in replies[JOBS_ROUTE]["jobs"] if job["name"] == "Full software checks")
        software["conclusion"] = "skipped"
        result = self.verify_release_minimum(replies, proof)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_release_minimum_retains_exact_push_candidate_and_normalized_proof(self):
        replies, proof = self.release_minimum_fixture()
        result = self.verify_release_minimum(replies, proof)
        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = json.loads((self.output / "promotion-candidate-receipt.json").read_bytes())
        self.assertEqual(evidence["scope"], "github_minimum_candidate_provenance_and_bytes")
        self.assertEqual(evidence["baseline_setup_sha256"], proof["baseline_setup_sha256"])
        self.assertEqual(evidence["release_minimum_sha256"],
                         sha256(json.dumps(proof, separators=(",", ":")).encode()).hexdigest())
        self.assertEqual(evidence["build_receipt_sha256"],
                         sha256((self.output / "candidate" / "build-receipt.json").read_bytes()).hexdigest())
        self.assertEqual(evidence["candidate_job_id"], str(replies[JOBS_ROUTE]["jobs"][-1]["id"]))
        self.assertFalse(any(key.endswith("_verified") for key in evidence))

        inputs = {k: v for k, v in self.inputs.items() if k != "OutputDirectory"}
        inputs["ArtifactSha256"] = evidence["artifact_sha256"]
        arguments = " ".join(f"-{key} '{value}'" for key, value in inputs.items())
        command = ["pwsh", "-NoProfile", "-NonInteractive", "-Command",
                   f"& $env:MINIMUM_VERIFIER -ReleaseMinimum -ProvenanceOnly {arguments} | ConvertTo-Json -Compress"]
        metadata = subprocess.run(command, capture_output=True, text=True, timeout=30,
                                  env=self.github_env(replies, metadata_only=True) | {"MINIMUM_VERIFIER": str(VERIFIER)})
        self.assertEqual(metadata.returncode, 0, metadata.stderr)
        self.assertEqual(json.loads(metadata.stdout), {key: evidence[key] for key in (
            "candidate_job_id", "candidate_job_started_at", "build_started_at", "artifact_expires_at",
        )})

    def test_client_collector_accepts_archived_minimum_and_requires_exact_pins(self):
        replies, proof = self.release_minimum_fixture()
        result = self.verify_release_minimum(replies, proof)
        self.assertEqual(result.returncode, 0, result.stderr)
        receipt = self.output / "promotion-candidate-receipt.json"
        candidate = self.output / "candidate"
        pins = json.loads(receipt.read_bytes())

        # Model a receipt issued before the checkout's Stable baseline advanced.
        proof["baseline_setup_sha256"] = sha256(b"previous Stable Light Setup").hexdigest()
        build = json.dumps(self.build_receipt | {"release_minimum": proof}, sort_keys=True).encode()
        (candidate / "build-receipt.json").write_bytes(build)
        pins.update(baseline_setup_sha256=proof["baseline_setup_sha256"], build_receipt_sha256=sha256(build).hexdigest(),
                    release_minimum_sha256=sha256(json.dumps(proof, separators=(",", ":")).encode()).hexdigest())
        script = r"""
            $ErrorActionPreference = 'Stop'
            . $env:FIXTURE_CLIENT_RULES
            Set-Location -LiteralPath $env:FIXTURE_ROOT
            $rule = Get-CleanSetupRule $env:FIXTURE_SCENARIO
            try {
                Get-ClientCandidate './candidate' './promotion-candidate-receipt.json' $rule | ConvertTo-Json -Depth 4
            } catch {
                [Console]::Error.WriteLine($_.Exception.Message)
                exit 1
            }
        """

        def collect(evidence, scenario="windows-11-offline-clean-no-egress"):
            receipt.write_text(json.dumps(evidence), encoding="utf-8")
            return subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                  capture_output=True, text=True, timeout=30, env={
                **os.environ, "FIXTURE_CLIENT_RULES": str(VERIFIER.with_name("setup_client_acceptance.ps1")),
                "FIXTURE_ROOT": str(self.output), "FIXTURE_SCENARIO": scenario,
            })

        for scenario, setup_pin, manifest_pin in (
            ("windows-11-offline-clean-no-egress", "offline_setup_sha256", "offline_install_manifest_sha256"),
            ("windows-10-light-missing-online", "setup_sha256", "install_manifest_sha256"),
        ):
            with self.subTest(scenario=scenario):
                result = collect(pins, scenario)
                self.assertEqual(result.returncode, 0, result.stderr)
                selected = json.loads(result.stdout)
                self.assertEqual(sha256(Path(selected["file"]).read_bytes()).hexdigest(), pins[setup_pin])
                self.assertEqual(selected["pins"]["manifest_sha256"], pins[manifest_pin])
                self.assertEqual(selected["pins"]["artifact_sha256"], pins["artifact_sha256"])

        for field, value, error in (
            ("scope", "unknown_candidate_scope", "Expected the verified Stable candidate provenance receipt"),
            ("scope", "github_candidate_provenance_and_bytes", "Expected the verified Stable candidate provenance receipt"),
            ("commit", "0" * 40, "Expected the production installer manifest for this commit"),
            ("sums_sha256", "0" * 64, "Checksum list differs from the build output"),
            ("setup_sha256", "0" * 64, "does not match the retained bytes (setup_sha256)"),
            ("offline_install_manifest_sha256", "0" * 64, "does not match the retained bytes (offline_install_manifest_sha256)"),
            ("sources_sha256", "0" * 64, "does not match the retained bytes (sources_sha256)"),
            ("build_receipt_sha256", "0" * 64, "does not match the retained bytes (build_receipt_sha256)"),
            ("baseline_setup_sha256", "0" * 64, "differs from the retained candidate or Stable baseline"),
            ("release_minimum_sha256", "0" * 64, "Release minimum evidence in the candidate archive differs"),
        ):
            with self.subTest(tamper=field):
                result = collect(pins | {field: value})
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(error, result.stderr)

        # The diagnostics path still requires its three independent checks.
        build = self.archive_files["build-receipt.json"]
        (candidate / "build-receipt.json").write_bytes(build)
        diagnostics = {key: value for key, value in pins.items() if key not in (
            "baseline_setup_sha256", "release_minimum_sha256",
        )} | {
            "scope": "github_candidate_provenance_and_bytes", "build_receipt_sha256": sha256(build).hexdigest(),
            "offline_setup_lifecycle_verified": True, "native_editor_stand_verified": True,
            "stable_upgrade_recovery_verified": True,
        }
        result = collect(diagnostics)
        self.assertEqual(result.returncode, 0, result.stderr)
        result = collect(diagnostics | {"stable_upgrade_recovery_verified": False})
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("Expected the verified Stable candidate provenance receipt", result.stderr)

    def test_release_minimum_rejects_wrong_run_and_step_provenance(self):
        for field, value in (("event", "workflow_dispatch"), ("head_branch", "release/branch"), ("run_attempt", 1)):
            with self.subTest(field=field):
                replies, proof = self.release_minimum_fixture()
                replies[ATTEMPT_ROUTE][field] = value
                self.assert_rejected(self.verify_release_minimum(replies, proof), "exact master")
        for case, error in (
            ("stale-job", "must run in the pinned attempt"),
            ("incomplete-step", "Required candidate step did not succeed"),
            ("early-install", "Release minimum timing"),
            ("late-offline", "Release minimum timing"),
            ("early-artifact", "created outside the pinned attempt job"),
            ("legacy-artifact", "Artifact metadata does not match"),
        ):
            with self.subTest(case=case):
                replies, proof = self.release_minimum_fixture()
                job = replies[JOBS_ROUTE]["jobs"][4]
                retain = replies[JOBS_ROUTE]["jobs"][-1]
                if case == "stale-job":
                    job["started_at"] = "2000-01-01T00:00:00Z"
                elif case == "incomplete-step":
                    job["steps"][0]["conclusion"] = "skipped"
                elif case == "early-install":
                    job["started_at"] = replies[JOBS_ROUTE]["jobs"][2]["steps"][0]["started_at"]
                elif case == "late-offline":
                    job["completed_at"] = job["steps"][0]["completed_at"] = retain["steps"][0]["completed_at"]
                elif case == "early-artifact":
                    replies[ARTIFACT_ROUTE]["created_at"] = retain["steps"][0]["completed_at"]
                else:
                    replies[ARTIFACT_ROUTE]["name"] = f"prismestra-promotion-candidate-2-{VERSION}"
                self.assert_rejected(self.verify_release_minimum(replies, proof), error)

    def selective_release_minimum_fixture(self):
        replies, proof = self.release_minimum_fixture()
        earlier_route = ATTEMPT_ROUTE.removesuffix("/2") + "/1"
        current_run = replies[ATTEMPT_ROUTE]
        replies[earlier_route] = current_run | {"run_attempt": 1, "conclusion": "failure"}
        current_jobs = replies[JOBS_ROUTE]["jobs"]
        retention_start = datetime.fromisoformat(current_jobs[-1]["started_at"])
        current_run["run_started_at"] = (retention_start - timedelta(minutes=1)).isoformat()
        for job in current_jobs[:-1]:
            job["id"] += 100
            job["completed_at"] = min(job["completed_at"], (retention_start - timedelta(minutes=2)).isoformat())
        rerun = current_jobs[4]
        rerun["started_at"] = (retention_start - timedelta(seconds=45)).isoformat()
        rerun["completed_at"] = (retention_start - timedelta(seconds=10)).isoformat()
        rerun["steps"][0]["started_at"] = (retention_start - timedelta(seconds=40)).isoformat()
        rerun["steps"][0]["completed_at"] = (retention_start - timedelta(seconds=20)).isoformat()
        return replies, proof, earlier_route

    def test_release_minimum_accepts_selective_retry_with_relabelled_jobs(self):
        replies, proof, _ = self.selective_release_minimum_fixture()
        result = self.verify_release_minimum(replies, proof)
        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = json.loads((self.output / "promotion-candidate-receipt.json").read_bytes())
        self.assertEqual(evidence["run_attempt"], "2")
        self.assertEqual(evidence["candidate_job_id"], str(replies[JOBS_ROUTE]["jobs"][-1]["id"]))

    def test_release_minimum_rejects_unproved_inherited_jobs_or_stale_retention(self):
        for case, error in (
            ("wrong-source-commit", "authenticate the start"),
            ("wrong-job-commit", "did not succeed in the pinned run"),
            ("failed-job", "did not succeed in the pinned run"),
            ("missing-job", "Expected one required job"),
            ("changed-step", "Required candidate step did not succeed"),
            ("before-run", "started before the original run"),
            ("overlaps-retry", "must run in the pinned attempt"),
            ("stale-retention", "must run in the pinned attempt"),
            ("new-build-old-tests", "Release minimum timing"),
        ):
            with self.subTest(case=case):
                replies, proof, earlier_route = self.selective_release_minimum_fixture()
                current = replies[JOBS_ROUTE]["jobs"]
                if case == "wrong-source-commit":
                    replies[earlier_route]["head_sha"] = "0" * 40
                elif case == "wrong-job-commit":
                    current[3]["head_sha"] = "0" * 40
                elif case == "failed-job":
                    current[3]["conclusion"] = "failure"
                elif case == "missing-job":
                    del current[3]
                elif case == "changed-step":
                    current[3]["steps"][0]["conclusion"] = "skipped"
                elif case == "before-run":
                    current[3]["started_at"] = "2000-01-01T00:00:00Z"
                elif case == "overlaps-retry":
                    current[3]["completed_at"] = current[-1]["started_at"]
                elif case == "stale-retention":
                    current[-1]["started_at"] = replies[earlier_route]["run_started_at"]
                    current[-1]["completed_at"] = replies[ATTEMPT_ROUTE]["run_started_at"]
                else:
                    current[2]["started_at"] = current[4]["started_at"]
                    current[2]["completed_at"] = current[4]["completed_at"]
                    current[2]["steps"][0]["started_at"] = current[4]["steps"][0]["started_at"]
                    current[2]["steps"][0]["completed_at"] = current[4]["steps"][0]["completed_at"]
                self.assert_rejected(self.verify_release_minimum(replies, proof), error)

    def test_release_minimum_rejects_inconsistent_retained_proof(self):
        for field, value, error in (
            ("release_minimum", None, "Expected one release_minimum object"),
            ("baseline_setup_sha256", "0" * 64, "(baseline_setup_sha256)"),
            ("setup_sha256", "0" * 64, "retained candidate"),
            ("installer_version", "0.0.0.0", "retained candidate"),
            ("light_report_sha256", "A" * 64, "Invalid release_minimum digest"),
            ("offline_report_sha256", ["0" * 64], "release_minimum string field"),
            ("extra", "0" * 64, "Unexpected or missing release_minimum fields"),
        ):
            with self.subTest(field=field):
                replies, proof = self.release_minimum_fixture()
                proof = None if value is None else proof | {field: value}
                self.assert_rejected(self.verify_release_minimum(replies, proof), error)

    def test_retains_exact_bytes_and_receipt(self):
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = json.loads((self.output / "promotion-candidate-receipt.json").read_text())
        self.assertEqual(evidence["installer_version"], VERSION)
        self.assertEqual(evidence["run_id"], "20")
        self.assertEqual(evidence["run_attempt"], "2")
        self.assertEqual(evidence["artifact_id"], "30")
        self.assertIs(evidence["offline_setup_lifecycle_verified"], True)
        self.assertIs(evidence["native_editor_stand_verified"], True)
        self.assertIs(evidence["stable_upgrade_recovery_verified"], True)
        self.assertEqual(evidence["artifact_sha256"], self.inputs["ArtifactSha256"])
        self.assertEqual(evidence["sums_sha256"], self.inputs["SumsSha256"])
        receipt = self.archive_files["build-receipt.json"]
        self.assertEqual(evidence["build_receipt_sha256"], sha256(receipt).hexdigest())
        self.assertEqual((self.output / "candidate" / "build-receipt.json").read_bytes(), receipt)
        self.assertEqual(evidence["setup_sha256"], sha256(self.setup).hexdigest())
        self.assertEqual(evidence["sources_sha256"], sha256(self.archive_files[f"Prismestra-Sources-{VERSION}.zip"]).hexdigest())
        self.assertEqual((self.output / "candidate.zip").read_bytes(), self.archive.read_bytes())

    def test_recovery_retains_exact_branch_archive_and_pins(self):
        result = self.verify_recovery()
        self.assertEqual(result.returncode, 0, result.stderr)
        evidence = json.loads((self.output / "recovery-setup-receipt.json").read_text())
        self.assertEqual(evidence, self.recovery_pins)
        self.assertEqual((self.output / "candidate.zip").read_bytes(), self.recovery_archive.read_bytes())

    def test_recovery_rejects_wrong_branch_and_attempt_artifact_names(self):
        for route, field, value, error in (
            (RECOVERY_ATTEMPT_ROUTE, "head_branch", "different/recovery", "pinned successful Windows CI attempt"),
            (RECOVERY_ARTIFACT_ROUTE, "name", "prismestra-verified-candidate-2", "Artifact metadata"),
            (RECOVERY_ARTIFACT_ROUTE, "name", f"prismestra-promotion-candidate-3-{RECOVERY_VERSION}", "Artifact metadata"),
        ):
            with self.subTest(route=route, field=field, value=value):
                replies = deepcopy(self.replies)
                replies[route][field] = value
                self.assert_rejected(self.verify_recovery(replies), error)

    def test_rejects_wrong_run_attempt_ref_workflow_and_commit(self):
        for field, value in (("id", 19), ("id", [20]), ("run_attempt", 1), ("head_branch", "v0.2.2"), ("workflow_id", 11),
                             ("head_sha", "b" * 40), ("conclusion", "failure")):
            with self.subTest(field=field):
                replies = deepcopy(self.replies)
                replies[ATTEMPT_ROUTE][field] = value
                self.assert_rejected(self.verify(replies), "Expected the pinned successful Windows CI attempt")

    def test_rejects_wrong_artifact_or_another_attempts_upload(self):
        for field, value in (("id", 31), ("name", f"prismestra-promotion-candidate-1-{VERSION}"),
                             ("name", "prismestra-verified-candidate-2"), ("digest", "sha256:" + "b" * 64)):
            with self.subTest(field=field):
                replies = deepcopy(self.replies)
                replies[ARTIFACT_ROUTE][field] = value
                self.assert_rejected(self.verify(replies), "Artifact metadata does not match")
        replies = deepcopy(self.replies)
        retention = replies[JOBS_ROUTE]["jobs"][-1]
        # A timestamp within the job can still precede the pinned upload.
        replies[ARTIFACT_ROUTE]["created_at"] = retention["steps"][0]["completed_at"]
        self.assert_rejected(self.verify(replies), "created outside the pinned attempt job")

    def test_rejects_expired_provenance(self):
        replies = deepcopy(self.replies)
        replies[ARTIFACT_ROUTE]["expires_at"] = "2000-01-01T00:00:00Z"
        self.assert_rejected(self.verify(replies), "provenance has expired")

    def test_rejects_candidate_retention_without_same_attempt_hosted_checks(self):
        replies = deepcopy(self.replies)
        replies[JOBS_ROUTE]["jobs"][3]["conclusion"] = "skipped"
        self.assert_rejected(self.verify(replies), "Required candidate job did not succeed")
        replies[JOBS_ROUTE]["jobs"][3]["conclusion"] = "success"
        replies[JOBS_ROUTE]["jobs"][3]["run_attempt"] = 1
        self.assert_rejected(self.verify(replies), "Required candidate job did not succeed")

    def test_rejects_reused_job_with_new_attempt_and_job_id_but_old_timing(self):
        replies = deepcopy(self.replies)
        attempt_start = datetime.fromisoformat(replies[ATTEMPT_ROUTE]["run_started_at"])
        software = next(job for job in replies[JOBS_ROUTE]["jobs"] if job["name"] == "Full software checks")
        # Selective retry can expose a fresh job ID and the current attempt
        # with the original timestamps even though this job never ran again.
        software.update(id=150, started_at=(attempt_start - timedelta(minutes=25)).isoformat(),
                        completed_at=(attempt_start - timedelta(minutes=5)).isoformat())
        self.assertEqual(software["run_attempt"], replies[ATTEMPT_ROUTE]["run_attempt"])
        self.assert_rejected(self.verify(replies), "Required candidate job timing is outside the pinned attempt:")

    def test_rejects_missing_attempt_start_and_reversed_job_timing(self):
        replies = deepcopy(self.replies)
        del replies[ATTEMPT_ROUTE]["run_started_at"]
        self.assert_rejected(self.verify(replies), "Missing the pinned Windows CI attempt start time.")

        replies = deepcopy(self.replies)
        software = next(job for job in replies[JOBS_ROUTE]["jobs"] if job["name"] == "Full software checks")
        started = datetime.fromisoformat(software["started_at"])
        software["completed_at"] = (started - timedelta(seconds=1)).isoformat()
        self.assert_rejected(self.verify(replies), "Required candidate job timing is outside the pinned attempt:")

    def test_rejects_a_green_job_without_completed_stable_recovery(self):
        for state in ("missing", "skipped", "duplicate", "after-byte-verification"):
            with self.subTest(state=state):
                replies = deepcopy(self.replies)
                jobs = replies[JOBS_ROUTE]["jobs"]
                recovery = next(job for job in jobs if job["name"] == "Windows lifecycle (stable-upgrade)")
                steps = recovery["steps"]
                error = "Required candidate step did not succeed"
                if state == "missing":
                    steps.clear()
                elif state == "skipped":
                    steps[0]["conclusion"] = "skipped"
                elif state == "duplicate":
                    steps.append(steps[0].copy())
                else:
                    steps[0]["completed_at"] = jobs[-1]["steps"][0]["completed_at"]
                    error = "Candidate retention preceded the completed Offline lifecycle"
                self.assert_rejected(self.verify(replies), error)

    def test_a_green_offline_job_requires_the_completed_lifecycle_step(self):
        replies = deepcopy(self.replies)
        jobs = replies[JOBS_ROUTE]["jobs"]
        offline = next(job for job in jobs if job["name"] == "Windows lifecycle (offline-setup)")
        step = offline["steps"].pop()
        self.assert_rejected(self.verify(replies), "Required candidate step did not succeed")
        offline["steps"].append(step)
        step["completed_at"] = jobs[-1]["steps"][0]["completed_at"]
        self.assert_rejected(self.verify(replies), "Candidate retention preceded the completed Offline lifecycle")

    def test_candidate_requires_staged_gui_selftest_in_build_order(self):
        for case in ("missing", "skipped", "failed", "duplicate", "no-build", "before-build", "late-lifecycle", "late-retain"):
            with self.subTest(case=case):
                replies = deepcopy(self.replies)
                jobs = {job["name"]: job for job in replies[JOBS_ROUTE]["jobs"]}
                steps = jobs["Build Windows Setup candidate"]["steps"]
                build, gui = steps
                error = "Required candidate step did not succeed"
                if case == "missing":
                    steps.remove(gui)
                elif case in ("skipped", "failed"):
                    gui["conclusion"] = "skipped" if case == "skipped" else "failure"
                elif case == "duplicate":
                    steps.append(gui.copy())
                elif case == "no-build":
                    steps.remove(build)
                elif case == "before-build":
                    gui["started_at"] = build["started_at"]
                    error = "native editor stand started before candidate build completion"
                elif case == "late-lifecycle":
                    gui["completed_at"] = jobs["Windows lifecycle (offline-setup)"]["steps"][0]["started_at"]
                    error = "native editor stand had not completed before Windows lifecycle"
                else:
                    for name, job in jobs.items():
                        if name.startswith("Windows lifecycle ("):
                            job["started_at"] = gui["completed_at"]
                    jobs["Retain verified Windows candidate"]["started_at"] = gui["started_at"]
                    error = "native editor stand had not completed before Retain"
                self.assert_rejected(self.verify(replies), error)

    def test_rejects_wrong_version_or_sums(self):
        self.assert_rejected(self.verify(InstallerVersion="0.2.3.0"), "Artifact metadata does not match")
        replies = deepcopy(self.replies)
        replies[ARTIFACT_ROUTE]["name"] = "prismestra-promotion-candidate-2-0.2.3.0"
        self.assert_rejected(self.verify(replies, InstallerVersion="0.2.3.0"), "Unexpected files in the candidate artifact ZIP")
        self.assert_rejected(self.verify(InstallerVersion="0.2.2.1"), "A Stable candidate must use a .0 installer version and master")
        self.assert_rejected(self.verify(SumsSha256="b" * 64), "Checksum list differs")

    def test_rejects_raw_zip_tampering_before_extraction(self):
        with self.archive.open("ab") as stream:
            stream.write(b"tampered")
        self.assert_rejected(self.verify(), "artifact ZIP SHA-256 differs")

    def test_rejects_changed_installer_with_valid_outer_pin(self):
        digest = self.write_archive(self.archive_files | {self.setup_name: b"tampered"})
        self.replies[ARTIFACT_ROUTE]["digest"] = f"sha256:{digest}"
        self.assert_rejected(self.verify(ArtifactSha256=digest), "File SHA-256 mismatch")

    def test_rejects_missing_build_receipt_with_valid_outer_pin(self):
        contents = self.archive_files.copy()
        contents.pop("build-receipt.json")
        digest = self.write_archive(contents)
        self.replies[ARTIFACT_ROUTE]["digest"] = f"sha256:{digest}"
        self.assert_rejected(self.verify(ArtifactSha256=digest), "Unexpected files in the candidate artifact ZIP")

    def test_rejects_wrong_build_receipt_hash_links_with_valid_outer_pin(self):
        links = [("sums_sha256",), ("sources_sha256",)]
        for field in ("executables_sha256", "install_manifests_sha256"):
            links.extend((field, name) for name in self.build_receipt[field])
        for field, *names in links:
            with self.subTest(field=field, names=names):
                receipt = deepcopy(self.build_receipt)
                if names:
                    receipt[field][names[0]] = "0" * 64
                else:
                    receipt[field] = "0" * 64
                digest = self.write_archive(self.archive_files | {"build-receipt.json": json.dumps(receipt).encode()})
                self.replies[ARTIFACT_ROUTE]["digest"] = f"sha256:{digest}"
                result = self.verify(ArtifactSha256=digest)
                self.assert_rejected(result, "Build receipt differs from the candidate")
                self.assertIn(f"({names[0] if names else field})", result.stderr)

    def accepted_record(self, commit=COMMIT):
        if commit != COMMIT:
            digest = self.write_candidate_fixture(commit)
            self.inputs.update(Commit=commit, ArtifactSha256=digest,
                               SumsSha256=self.build_receipt["sums_sha256"])
            self.replies[ATTEMPT_ROUTE]["head_sha"] = commit
            self.replies[ARTIFACT_ROUTE]["workflow_run"]["head_sha"] = commit
            self.replies[ARTIFACT_ROUTE]["digest"] = f"sha256:{digest}"
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)
        candidate = json.loads((self.output / "promotion-candidate-receipt.json").read_text())
        baseline = json.loads(VERIFIER.with_name("stable-upgrade-baseline.lock.json").read_text())["sha256"]
        now = datetime.now(timezone.utc)
        recovery = self.recovery_pins.copy()
        recovery_payload = {key: recovery[key] for key in ("setup_sha256", "manifest_sha256", "app_sha256", "backend_sha256")}
        record = {
            "schema": 1, "tag": "v0.2.2", "tag_object": TAG_OBJECT, "candidate": candidate,
            "recovery_setup": recovery,
            "baseline_setup_sha256": baseline, "approved_at": now.isoformat(),
            "matrix_frozen_at": (now - timedelta(days=2)).isoformat(), "receipts": [],
        }

        def accept(scenario, family="windows-11", variant="light", **conditions):
            archive = variant == "offline"
            if "setup_exit_code" in conditions:
                conditions.setdefault("reboot_required", False)
            if scenario.startswith("upgrade-") or scenario == "uninstall-other-profile":
                conditions.setdefault("previous_setup_sha256", baseline)
            record["receipts"].append({
                "scenario": scenario, "result": "passed", "outcome": "scenario-verified",
                "source": "windows-client", "family": family, "variant": variant,
                "platform": "windows-client-x64", "os_build": "10.0.18362" if family == "windows-10" else "10.0.22000",
                "original_account": "standard-user", "elevation": "alternate-account",
                "reboot": "not-required",
                "evidence_sha256": sha256(scenario.encode()).hexdigest(),
                "tested_at": (now - timedelta(minutes=5)).isoformat(),
                "valid_until": (now + timedelta(days=7)).isoformat(),
                "commit": commit, "artifact_id": "30", "artifact_sha256": candidate["artifact_sha256"],
                "installer_sha256": candidate["offline_setup_sha256" if archive else "setup_sha256"],
                "manifest_sha256": candidate["offline_install_manifest_sha256" if archive else "install_manifest_sha256"],
                "app_sha256": candidate["app_sha256"], "backend_sha256": candidate["backend_sha256"],
                **conditions,
            })

        tested = now - timedelta(minutes=5)
        for family in ("windows-10", "windows-11"):
            for mode, variant, prereq, network, outcome in (
                ("light-present-offline", "light", "present", "blocked", "installed"),
                ("light-missing-online", "light", "missing", "allowed", "installed"),
                ("light-missing-offline", "light", "missing", "blocked", "webview-unavailable-no-changes"),
                ("offline-clean-no-egress", "offline", "missing", "blocked", "installed"),
            ):
                accept(f"{family}-{mode}", family, variant, outcome=outcome, egress=network,
                       webview2_before=prereq, vc_runtime_before=prereq,
                       tested_at=tested.strftime("%Y-%m-%dT%H:%M:%S.%f0+00:00"),
                       valid_until=(tested + timedelta(days=30)).strftime("%Y-%m-%dT%H:%M:%S.%f0+00:00"),
                       setup_exit_code=7 if mode == "light-missing-offline" else 0)
        accept("upgrade-same-owner", original_account="installed-owner", elevation="same-account", setup_exit_code=0)
        accept("upgrade-different-owner", original_account="different-user", outcome="owner-rejected-no-changes",
               setup_exit_code=7)
        accept("upgrade-alternate-elevation", original_account="installed-owner", outcome="owner-rejected-no-changes",
               setup_exit_code=7)
        accept("upgrade-task-conflict", outcome="conflict-rejected-no-changes", setup_exit_code=7)
        accept("upgrade-post-replacement-recovery", reboot="verified-after-sign-in", setup_exit_code=0)
        accept("upgrade-incomplete-intent", outcome="interrupted-intent-reconciled-and-install-verified",
               setup_exit_code=0)
        accept("upgrade-task-failure", outcome="task-failed-then-retry-verified", setup_exit_code=0)
        accept("upgrade-repair-missing-runtime", setup_exit_code=0)
        for scenario in ("rename-keeps-output", "route-change-keeps-other-outputs", "openrgb-recovery-with-malformed-neighbor"):
            accept(scenario)
        target = "a" * 64
        preserved = {"account_sha256": target, "unrelated_startup_present": True, "unrelated_startup_sha256": "b" * 64,
                     "profile_sha256": "c" * 64, "bindings_sha256": "d" * 64}
        unloaded = {"account_sha256": target, "loaded": False, "hku_sid_present": False, "hku_classes_present": False}
        accept("uninstall-other-profile", target_profile="signed-out", original_account="different-user",
               effective_uninstaller_account="different-user",
               outcome="owned-startup-removed-foreign-values-and-data-preserved",
               uninstall_observations={
                   "before": preserved | {"owned_startup_present": True},
                   "unloaded_before": unloaded.copy(), "unloaded_after": unloaded.copy(),
                   "signed_out_window": {"account_sha256": target, "method": "controlled-account",
                                         "started_at": (now - timedelta(minutes=10)).strftime("%Y-%m-%dT%H:%M:%S.%f0Z"),
                                         "finished_at": (now - timedelta(minutes=6)).strftime("%Y-%m-%dT%H:%M:%S.%f0Z"),
                                         "target_logon_observed": False, "evidence_sha256": "1" * 64},
                   "uninstaller": {"initiating_account_sha256": "e" * 64, "effective_account_sha256": "f" * 64,
                                   "sha256": "0" * 64, "manifest_sha256": candidate["install_manifest_sha256"],
                                   "app_sha256": candidate["app_sha256"], "backend_sha256": candidate["backend_sha256"],
                                   "exit_code": 0},
                   "after": preserved | {"startup_name_present": False, "app_removed": True, "registration_removed": True},
               })
        accept("profile-apply-save-restart", offline_binding="accepted-binding-preserved")
        accept("profile-draft-return", live_binding_removal="restored-on-return")
        accept("profile-import-json-zip", editors="win32-and-webview2", outcome="preview-then-explicit-apply")
        accept("connection-layout-confirmation", transports="openrgb-wled-surplife")
        candidate_payload = {"setup_sha256": candidate["setup_sha256"], "manifest_sha256": candidate["install_manifest_sha256"],
                             "app_sha256": candidate["app_sha256"], "backend_sha256": candidate["backend_sha256"]}
        preserved_recovery = {"profile_sha256": "1" * 64, "bindings_sha256": "2" * 64,
                              "policy_owner_sha256": "3" * 64, "task_authority_sha256": "4" * 64,
                              "payload_verified": True, "tasks_enabled": True}
        recovery_observations = {
            stage: (preserved_recovery | payload | {"policy_app_sha256": payload["app_sha256"],
                                                   "policy_backend_sha256": payload["backend_sha256"]})
            for stage, payload in (("before", candidate_payload), ("after", recovery_payload))
        }
        recovery_observations["after"].update(manifest_commit=recovery["commit"],
                                              manifest_installer_version=recovery["installer_version"])
        accept("recovery-upgrade-compatible", outcome="compatible-profile-policy-task-and-verified-payload", setup_exit_code=0,
               previous_setup_sha256=candidate["setup_sha256"], recovery_setup_sha256=recovery["setup_sha256"],
               recovery_commit=recovery["commit"], recovery_installer_version=recovery["installer_version"],
               original_account="installed-owner", elevation="same-account", recovery_observations=recovery_observations)
        for scenario, fields in PHYSICAL_OBSERVATIONS.items():
            accept(scenario, source="physical-hardware",
                   physical_observations=dict.fromkeys(("ordinary_installed_resident_observed", *fields), True),
                   reboot="verified-after-sign-in" if scenario == "physical-output-after-sign-in" else "not-required")
        return record

    def verify_record(self, record, *options, tag_object=TAG_OBJECT, commit=COMMIT):
        path = self.root / "protected.json"
        path.write_text(record if isinstance(record, str) else json.dumps(record))
        command = ["pwsh", "-NoProfile", "-NonInteractive", "-File", str(RECORD_VERIFIER),
                   "-Path", str(path), "-Tag", "v0.2.2", "-Commit", commit]
        if tag_object is not None:
            command.extend(("-TagObject", tag_object))
        return subprocess.run(command + list(options), capture_output=True, text=True, timeout=30)

    def preparation_inputs(self, record):
        candidate = self.root / "candidate-receipt.json"
        candidate.write_text(json.dumps(record["candidate"]), encoding="utf-8")
        recovery = self.root / "recovery-setup.json"
        recovery.write_text(json.dumps(record["recovery_setup"]), encoding="utf-8")
        reports = self.root / "local-reports"
        reports.mkdir()
        typed_observations = ("physical_observations", "uninstall_observations", "recovery_observations")
        for receipt in record["receipts"]:
            report = {
                "schema": 1,
                "receipt": {key: value for key, value in receipt.items()
                            if key not in ("evidence_sha256", *typed_observations)},
                "observations": {"local_note": "fixture-private-observation-ж"},
                **{key: receipt[key] for key in typed_observations if key in receipt},
            }
            raw = json.dumps(report, indent=2, ensure_ascii=False).replace("\n", "\r\n")
            (reports / f'{receipt["scenario"]}.json').write_bytes(raw.encode("utf-8") + b"\r\n")
        result = subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-File", str(CLIENT_SETUP_FIXTURES),
             "-PromotionReportsDirectory", str(reports)],
            capture_output=True, text=True, timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return {
            "CandidateReceipt": str(candidate), "CandidateArchive": str(self.output / "candidate.zip"),
            "RecoverySetupRecord": str(recovery), "RecoveryArchive": str(self.recovery_archive),
            "ReportsDirectory": str(reports), "Tag": record["tag"],
            "MatrixFrozenAt": record["matrix_frozen_at"], "ApprovedAt": record["approved_at"],
        }

    def prepare_record(self, inputs, output, *options, cwd=None, replies=None):
        command = ["pwsh", "-NoProfile", "-NonInteractive", "-File", str(RECORD_PREPARER.resolve())]
        for key, value in (inputs | {"OutputFile": str(output)}).items():
            command.extend((f"-{key}", value))
        env = {key: value for key, value in self.github_env(replies, metadata_only=True).items()
               if not key.startswith("GIT_")}
        result = subprocess.run(command + list(options), cwd=cwd or self.root, env=env,
                                capture_output=True, text=True, timeout=30)
        # ConciseView on Windows wraps messages inside a colored continuation gutter.
        plain = re.sub(r"\x1b\[[0-9;]*m", "", result.stderr)
        result.stderr = re.sub(r"\n[ \t]*\|[ \t]+", " ", plain)
        return result

    def test_prepares_release_minimum_draft_from_live_metadata_and_reserved_bytes(self):
        replies, proof = self.release_minimum_fixture()
        verified = self.verify_release_minimum(replies, proof)
        self.assertEqual(verified.returncode, 0, verified.stderr)
        receipt_path = self.output / "promotion-candidate-receipt.json"
        candidate = json.loads(receipt_path.read_bytes())
        approved = datetime.now(timezone.utc).isoformat()
        inputs = {
            "CandidateReceipt": str(receipt_path), "CandidateArchive": str(self.output / "candidate.zip"),
            "Tag": "v0.2.2", "ApprovedAt": approved,
        }
        output = self.root / "minimum-draft.json"
        drafted = self.prepare_record(inputs, output, replies=replies)
        self.assertEqual(drafted.returncode, 0, drafted.stderr)
        self.assertEqual(json.loads(output.read_bytes()), {
            "schema": 2, "tag": "v0.2.2", "candidate": candidate, "approved_at": approved,
        })
        output.unlink()

        for field, value, error in (
            ("candidate_job_id", "999", "live candidate provenance differs"),
            ("baseline_setup_sha256", "0" * 64, "baseline differs from the checkout upgrade pin"),
            ("build_receipt_sha256", "0" * 64, "Candidate archive differs from the receipt"),
            ("release_minimum_sha256", "0" * 64, "evidence in the candidate archive differs"),
        ):
            with self.subTest(field=field):
                receipt_path.write_text(json.dumps(candidate | {field: value}))
                rejected = self.prepare_record(inputs, output, replies=replies)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(error, rejected.stderr)
                self.assertFalse(output.exists())

        receipt_path.write_text(json.dumps(candidate))
        replies[ATTEMPT_ROUTE]["event"] = "workflow_dispatch"
        rejected = self.prepare_record(inputs, output, replies=replies)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("exact master push", rejected.stderr)
        self.assertFalse(output.exists())

    def test_release_minimum_record_replay_keeps_exact_digest_and_provenance_requirements(self):
        replies, proof = self.release_minimum_fixture()
        verified = self.verify_release_minimum(replies, proof)
        self.assertEqual(verified.returncode, 0, verified.stderr)
        candidate = json.loads((self.output / "promotion-candidate-receipt.json").read_bytes())
        sealed = {"schema": 2, "tag": "v0.2.2", "tag_object": TAG_OBJECT,
                  "candidate": candidate, "approved_at": datetime.now(timezone.utc).isoformat()}
        current = self.verify_record(sealed)
        self.assertEqual(current.returncode, 0, current.stderr)
        older = deepcopy(sealed)
        older["candidate"]["baseline_setup_sha256"] = "0" * 64
        replay = self.verify_record(older, "-VerifyExisting")
        self.assertEqual(replay.returncode, 0, replay.stderr)
        for field in ("build_receipt_sha256", "release_minimum_sha256", "candidate_job_id"):
            with self.subTest(field=field):
                invalid = deepcopy(sealed)
                del invalid["candidate"][field]
                rejected = self.verify_record(invalid, "-VerifyExisting")
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(field, rejected.stderr)

    def test_preparation_rejects_clean_setup_when_original_observations_contradict_passed_receipt(self):
        inputs = self.preparation_inputs(self.accepted_record())
        scenario = "windows-11-offline-clean-no-egress"
        path = Path(inputs["ReportsDirectory"]) / f"{scenario}.json"
        original = json.loads(path.read_bytes())
        self.assertEqual(original["receipt"]["setup_exit_code"], 0)
        output = self.root / "inconsistent-draft.json"
        for keys, value, error in (
            (("observations",), None, "Missing clean Setup observations"),
            (("observations", "attempt", "exit_code"), 7, "complete installation"),
            (("observations", "before", "trial_id"), None, "same ordered trial"),
            (("observations", "attempt", "setup_sha256"), "0" * 64, "same ordered trial"),
            (("observations", "attempt", "log_facts", "reboot_required"), True, "requested a restart"),
            (("observations", "after", "host", "boot_at"), "2000-01-01T00:00:00Z", "changed boot"),
            (("observations", "after", "host", "account_sha256"), "0" * 64, "context changed"),
            (("observations", "after", "payload", "manifest_sha256"), "0" * 64, "Installed payload differs"),
            (("observations", "after", "product", "install"), "true", "expected boolean"),
            (("observations", "before", "product", "startup_task"), True, "absence of startup_task"),
            (("observations", "witness"), None, "Missing clean Setup observation (witness)"),
            (("observations", "witness", "egress"), "allowed", "egress measurement and UAC witness"),
            (("observations", "witness", "finished_at"), "2000-01-01T00:00:00Z", "egress measurement and UAC witness"),
            (("receipt", "reboot"), "verified-after-sign-in", "Receipt differs from clean Setup observations"),
        ):
            with self.subTest(field=".".join(keys)):
                report = deepcopy(original)
                parent = report
                for key in keys[:-1]:
                    parent = parent[key]
                if value is None:
                    del parent[keys[-1]]
                else:
                    parent[keys[-1]] = value
                path.write_text(json.dumps(report), encoding="utf-8")
                rejected = self.prepare_record(inputs, output)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
                self.assertIn(error, rejected.stderr)
                self.assertFalse(output.exists())

    def test_prepares_a_valid_draft_with_exact_report_digests_and_no_private_observations(self):
        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft.json"
        result = self.prepare_record(inputs, output)
        self.assertEqual(result.returncode, 0, result.stderr)
        raw = output.read_bytes()
        self.assertNotIn(b"fixture-private-observation", raw)
        draft = json.loads(raw)
        self.assertEqual(draft["recovery_setup"], record["recovery_setup"])
        self.assertNotIn("observations", draft)
        self.assertNotIn("tag_object", draft)
        verified = self.verify_record(draft, "-BeforeTagCreation", tag_object=None)
        self.assertEqual(verified.returncode, 0, verified.stderr)
        reports = Path(inputs["ReportsDirectory"])
        expected = {}
        for receipt in record["receipts"]:
            scenario = receipt["scenario"]
            report = reports / f"{scenario}.json"
            expected[scenario] = receipt | {"evidence_sha256": sha256(report.read_bytes()).hexdigest()}
        self.assertEqual({receipt["scenario"]: receipt for receipt in draft["receipts"]}, expected)

    def test_physical_observations_must_be_exact_true_json_booleans_in_raw_and_protected_records(self):
        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft.json"
        reports = Path(inputs["ReportsDirectory"])
        scenario = "direct-before-sdk-find-and-apply"
        report = reports / f"{scenario}.json"
        original = json.loads(report.read_bytes())
        fields = original["physical_observations"]
        first = next(iter(fields))
        legacy = deepcopy(record)
        for receipt in legacy["receipts"]:
            receipt.pop("physical_observations", None)
        rejected = self.verify_record(legacy)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("Missing physical observations", rejected.stderr)
        replay = self.verify_record(legacy, "-VerifyExisting")
        self.assertEqual(replay.returncode, 0, replay.stderr)

        report.write_text(json.dumps({key: value for key, value in original.items()
                                      if key != "physical_observations"}), encoding="utf-8")
        rejected = self.prepare_record(inputs, output)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Missing physical observations: {scenario}", rejected.stderr)
        self.assertFalse(output.exists())

        marker = "__raw_physical_observations__"
        protected = deepcopy(record)
        protected_receipt = next(receipt for receipt in protected["receipts"] if receipt["scenario"] == scenario)
        protected_receipt["physical_observations"] = marker
        original["physical_observations"] = marker
        remaining = {key: value for key, value in fields.items() if key != first}
        serialized = json.dumps(fields)
        for name, raw in (
            ("missing field", json.dumps(remaining)),
            ("unknown field", json.dumps(fields | {"extra_claim": True})),
            ("wrong case", json.dumps(remaining | {first.upper(): True})),
            ("false", json.dumps(fields | {first: False})),
            ("string", json.dumps(fields | {first: "true"})),
            ("number", json.dumps(fields | {first: 1})),
            ("array", "[]"),
            ("duplicate field", f"{{{json.dumps(first)}: true, {serialized[1:]}"),
        ):
            with self.subTest(name=name):
                report.write_text(json.dumps(original).replace(json.dumps(marker), raw, 1), encoding="utf-8")
                rejected = self.prepare_record(inputs, output)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
                self.assertFalse(output.exists())
                protected_json = json.dumps(protected).replace(json.dumps(marker), raw, 1)
                for options in ((), ("-VerifyExisting",)):
                    rejected = self.verify_record(protected_json, *options)
                    self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                    self.assertIn(scenario, rejected.stderr)

        report.write_text(json.dumps(original | {"physical_observations": fields}), encoding="utf-8")
        nonphysical = record["receipts"][0]["scenario"]
        other_report = reports / f"{nonphysical}.json"
        other_report.write_text(json.dumps(json.loads(other_report.read_bytes()) |
                                           {"physical_observations": fields}), encoding="utf-8")
        rejected = self.prepare_record(inputs, output)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Unexpected physical observations: {nonphysical}", rejected.stderr)
        self.assertFalse(output.exists())
        record["receipts"][0]["physical_observations"] = fields
        rejected = self.verify_record(record)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Unexpected physical observations: {nonphysical}", rejected.stderr)

    def test_preparation_refuses_substituted_or_missing_reports(self):
        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft.json"
        scenario = record["receipts"][0]["scenario"]
        report = Path(inputs["ReportsDirectory"]) / f"{scenario}.json"
        original = report.read_bytes()
        for field, value, error in (
            ("artifact_id", "31", "Receipt differs from clean Setup observations (artifact_id)"),
            ("outcome", "wrong-outcome", "Receipt differs from clean Setup observations (outcome)"),
            ("target_profile", "fixture-private-account", "Unexpected acceptance field"),
        ):
            with self.subTest(field=field):
                changed = json.loads(original)
                changed["receipt"][field] = value
                report.write_text(json.dumps(changed), encoding="utf-8")
                result = self.prepare_record(inputs, output)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(error, result.stderr)
                self.assertIn(scenario, result.stderr)
                self.assertNotIn("fixture-private-account", result.stdout + result.stderr)
                self.assertFalse(output.exists())
        report.unlink()
        result = self.prepare_record(inputs, output)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(f"Missing mandatory acceptance scenario: {scenario}", result.stderr)
        self.assertFalse(output.exists())

    def test_preparation_requires_the_exact_local_reserve_and_recovery_files(self):
        inputs = self.preparation_inputs(self.accepted_record())
        output = self.root / "draft.json"
        alternate = self.root / "substitute"
        alternate.mkdir()
        for key in ("CandidateArchive", "RecoveryArchive"):
            original = Path(inputs[key])
            with self.subTest(argument=key, condition="omitted"):
                result = self.prepare_record({name: value for name, value in inputs.items() if name != key}, output)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(key, result.stderr)
                self.assertFalse(output.exists())
            with self.subTest(argument=key, condition="missing"):
                missing = alternate / ("missing-" + original.name)
                result = self.prepare_record(inputs | {key: str(missing)}, output)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(missing.name, result.stderr)
                self.assertFalse(output.exists())
            with self.subTest(argument=key, condition="substituted"):
                replacement = alternate / original.name
                shutil.copyfile(original, replacement)
                with ZipFile(replacement, "a") as zipped:
                    zipped.comment = b"different archive with identical members"
                result = self.prepare_record(inputs | {key: str(replacement)}, output)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn("Candidate artifact ZIP SHA-256 differs from the pin.", result.stderr)
                self.assertFalse(output.exists())

    def test_preparation_rejects_recovery_archive_without_github_provenance(self):
        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft-with-unverified-recovery.json"
        pin_path = Path(inputs["RecoverySetupRecord"])
        for field in RECOVERY_PROVENANCE_FIELDS:
            with self.subTest(missing_pin=field):
                pins = record["recovery_setup"].copy()
                del pins[field]
                pin_path.write_text(json.dumps(pins), encoding="utf-8")
                rejected = self.prepare_record(inputs, output)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(f"Missing recovery artifact provenance: {field}.", rejected.stderr)
                self.assertFalse(output.exists())
        pin_path.write_text(json.dumps(record["recovery_setup"]), encoding="utf-8")
        for route, field, value, error in (
            (RECOVERY_ARTIFACT_ROUTE, "digest", "sha256:" + "0" * 64, "Artifact metadata"),
            (RECOVERY_ATTEMPT_ROUTE, "run_attempt", 2, "pinned successful Windows CI attempt"),
        ):
            with self.subTest(route=route, field=field):
                replies = deepcopy(self.replies)
                replies[route][field] = value
                rejected = self.prepare_record(inputs, output, replies=replies)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(error, rejected.stderr)
                self.assertFalse(output.exists())

    def test_preparation_checks_retained_recovery_archive_after_download_expires(self):
        replies = deepcopy(self.replies)
        artifact = replies[RECOVERY_ARTIFACT_ROUTE]
        expired_at = datetime.fromisoformat(artifact["created_at"]) + timedelta(minutes=30)
        artifact.update(expired=True, expires_at=expired_at.isoformat())
        self.assert_rejected(self.verify_recovery(replies), "Candidate artifact provenance has expired")

        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft-with-retained-recovery.json"
        result = self.prepare_record(inputs, output, replies=replies)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(output.read_text())["recovery_setup"], self.recovery_pins)

    def test_recovery_archive_binds_light_installer_and_installed_payload_to_raw_evidence(self):
        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft.json"
        recovery = Path(inputs["RecoverySetupRecord"])
        report = Path(inputs["ReportsDirectory"]) / "recovery-upgrade-compatible.json"
        original_report = json.loads(report.read_bytes())
        offline_hashes = {
            "setup_sha256": sha256(self.recovery_files[f"Prismestra-Setup-Offline-{RECOVERY_VERSION}-x64.exe"]).hexdigest(),
            "manifest_sha256": sha256(self.recovery_files["offline-install-manifest.json"]).hexdigest(),
        }
        for pins in (offline_hashes, {"app_sha256": "0" * 64}, {"backend_sha256": "0" * 64}):
            with self.subTest(pins=tuple(pins)):
                changed = deepcopy(original_report)
                after = changed["recovery_observations"]["after"]
                after.update(pins)
                if "setup_sha256" in pins:
                    changed["receipt"]["recovery_setup_sha256"] = pins["setup_sha256"]
                for key in ("app_sha256", "backend_sha256"):
                    if key in pins:
                        after[f"policy_{key}"] = pins[key]
                report.write_text(json.dumps(changed), encoding="utf-8")
                recovery.write_text(json.dumps(record["recovery_setup"] | pins), encoding="utf-8")
                result = self.prepare_record(inputs, output)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertRegex(result.stderr, rf"Recovery archive differs from the record for ({'|'.join(pins)})\.")
                self.assertFalse(output.exists())

    def test_matching_reserve_digest_does_not_override_conflicting_receipt_hashes(self):
        record = self.accepted_record()
        inputs = self.preparation_inputs(record)
        output = self.root / "draft.json"
        receipt = Path(inputs["CandidateReceipt"])
        candidate = record["candidate"]
        self.assertEqual(sha256(Path(inputs["CandidateArchive"]).read_bytes()).hexdigest(), candidate["artifact_sha256"])
        for field, error in (
            ("sums_sha256", "Checksum list differs from the build output."),
            ("build_receipt_sha256", "Candidate archive differs from the receipt for build_receipt_sha256."),
            ("sources_sha256", "Candidate archive differs from the receipt for sources_sha256."),
        ):
            with self.subTest(field=field):
                receipt.write_text(json.dumps(candidate | {field: "0" * 64}), encoding="utf-8")
                result = self.prepare_record(inputs, output)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(error, result.stderr)
                self.assertFalse(output.exists())

        recovery = Path(inputs["RecoverySetupRecord"])
        recovery.write_text(json.dumps(record["recovery_setup"] | {"sums_sha256": "0" * 64}), encoding="utf-8")
        receipt.write_text(json.dumps(candidate), encoding="utf-8")
        result = self.prepare_record(inputs, output)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("Checksum list differs from the build output.", result.stderr)
        self.assertFalse(output.exists())

    def test_preparation_does_not_overwrite_an_existing_output(self):
        inputs = self.preparation_inputs(self.accepted_record())
        output = self.root / "draft.json"
        original = b"existing output\r\n"
        output.write_bytes(original)
        result = self.prepare_record(inputs, output)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(output.read_bytes(), original)

    @unittest.skipUnless(shutil.which("git"), "requires Git for the local tag fixture")
    def test_seals_only_the_exact_approved_draft_with_the_local_annotated_tag(self):
        repo = self.root / "tag-fixture"
        repo.mkdir()
        hooks = self.root / "empty-hooks"
        hooks.mkdir()
        env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}

        def git(*args):
            result = subprocess.run(
                ["git", "-c", "user.name=Release Fixture", "-c", "user.email=fixture@example.invalid",
                 "-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false",
                 "-c", f"core.hooksPath={hooks}", *args],
                cwd=repo, env=env, capture_output=True, text=True, timeout=10,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout.strip()

        git("init", "--object-format=sha1")
        git("commit", "--allow-empty", "-m", "Fixture candidate")
        commit = git("rev-parse", "HEAD")
        record = self.accepted_record(commit)
        inputs = self.preparation_inputs(record)
        draft = self.root / "approved-draft.json"
        result = self.prepare_record(inputs, draft, cwd=repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        before = draft.read_bytes()
        self.assertEqual(git("tag", "--list"), "")

        replies = deepcopy(self.replies)
        del replies[RECOVERY_ARTIFACT_ROUTE]
        new_draft = self.root / "draft-after-artifact-removal.json"
        result = self.prepare_record(inputs, new_draft, cwd=repo, replies=replies)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(f"GitHub did not return {RECOVERY_ARTIFACT_ROUTE}.", result.stderr)
        self.assertFalse(new_draft.exists())

        output = self.root / "sealed.json"
        approved_sha256 = sha256(before).hexdigest()
        trailer = f"{DRAFT_PIN}: {approved_sha256}"
        pin = ("-ApprovedDraftSha256", approved_sha256)
        options = ("-UseLocalTag", "-ApprovedDraft", str(draft), *pin)
        for annotation, error in (
            ("Fixture stable release", "annotated tag must contain one exact"),
            (f"{DRAFT_PIN}: invalid", "annotated tag must contain one exact"),
            (f"{trailer}\n{trailer}", "annotated tag must contain one exact"),
            (f"{DRAFT_PIN}: {'0' * 64}", "pins a different approved promotion draft"),
        ):
            with self.subTest(annotation=annotation):
                git("tag", "-fa", record["tag"], "-m", annotation, commit)
                result = self.prepare_record(inputs, output, *options, cwd=repo)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(error, result.stderr)
                self.assertFalse(output.exists())

        scenario = "windows-11-offline-clean-no-egress"
        report_path = Path(inputs["ReportsDirectory"]) / f"{scenario}.json"
        original_report = report_path.read_bytes()
        inconsistent_report = json.loads(original_report)
        inconsistent_report["observations"]["attempt"]["exit_code"] = 7
        inconsistent_bytes = json.dumps(inconsistent_report).encode()
        inconsistent_draft = self.root / "inconsistent-approved-draft.json"
        inconsistent_draft.write_bytes(before.replace(
            sha256(original_report).hexdigest().encode(), sha256(inconsistent_bytes).hexdigest().encode()
        ))
        inconsistent_pin = sha256(inconsistent_draft.read_bytes()).hexdigest()
        git("tag", "-fa", record["tag"], "-m", f"{DRAFT_PIN}: {inconsistent_pin}", commit)
        report_path.write_bytes(inconsistent_bytes)
        try:
            result = self.prepare_record(
                inputs, output, "-UseLocalTag", "-ApprovedDraft", str(inconsistent_draft),
                "-ApprovedDraftSha256", inconsistent_pin, cwd=repo,
            )
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn(f"Invalid clean Setup observations: {scenario}", result.stderr)
            self.assertFalse(output.exists())
        finally:
            report_path.write_bytes(original_report)

        git("tag", "-fa", record["tag"], "-m", "Fixture stable release", "-m", trailer, commit)
        tag_object = git("rev-parse", f'refs/tags/{record["tag"]}')
        result = self.prepare_record(inputs, output, *options, cwd=repo, replies=replies)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(output.read_bytes(), before[:-1] + f',"tag_object":"{tag_object}"}}'.encode())
        sealed = json.loads(output.read_bytes())
        self.assertEqual(sealed.pop("tag_object"), tag_object)
        self.assertEqual(sealed, json.loads(before))
        self.assertEqual(draft.read_bytes(), before)
        verified = self.verify_record(sealed | {"tag_object": tag_object}, tag_object=tag_object, commit=commit)
        self.assertEqual(verified.returncode, 0, verified.stderr)

        refused = self.root / "refused.json"
        for key in ("CandidateArchive", "RecoveryArchive"):
            with self.subTest(seal_rechecks=key):
                file = Path(inputs[key])
                original_bytes = file.read_bytes()
                try:
                    file.write_bytes(original_bytes + b"changed after draft approval")
                    result = self.prepare_record(inputs, refused, *options, cwd=repo, replies=replies)
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertIn("Candidate artifact ZIP SHA-256 differs from the pin.", result.stderr)
                    self.assertFalse(refused.exists())
                    self.assertEqual(draft.read_bytes(), before)
                finally:
                    file.write_bytes(original_bytes)

        draft.write_bytes(before + b"\n")
        result = self.prepare_record(inputs, refused, *options, cwd=repo)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("Approved pre-tag draft SHA-256 differs from the supplied pin", result.stderr)
        self.assertFalse(refused.exists())
        draft.write_bytes(before)

        scenario = record["receipts"][0]["scenario"]
        report = Path(inputs["ReportsDirectory"]) / f"{scenario}.json"
        report.write_bytes(report.read_bytes().replace(b"fixture-private-observation", b"edited-private-observation"))
        result = self.prepare_record(inputs, refused, *options, cwd=repo)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("differs from the approved pre-tag draft", result.stderr)
        self.assertFalse(refused.exists())
        self.assertEqual(draft.read_bytes(), before)

        replacement = self.root / "replacement-draft.json"
        result = self.prepare_record(inputs, replacement, cwd=repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        replacement_sha256 = sha256(replacement.read_bytes()).hexdigest()
        self.assertNotEqual(replacement_sha256, approved_sha256)
        result = self.prepare_record(
            inputs, refused, "-UseLocalTag", "-ApprovedDraft", str(replacement),
            "-ApprovedDraftSha256", replacement_sha256, cwd=repo,
        )
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("pins a different approved promotion draft", result.stderr)
        self.assertFalse(refused.exists())

    def test_protected_record_requires_complete_exact_current_acceptance(self):
        record = self.accepted_record()
        result = self.verify_record(record)
        self.assertEqual(result.returncode, 0, result.stderr)
        for field, value in (
            ("result", "passed_with_restart_pending"), ("artifact_id", "31"), ("app_sha256", "e" * 64),
            ("manifest_sha256", "1" * 64), ("egress", "allowed"), ("source", "hosted-ci"),
            ("os_build", "10.0.19045"), ("valid_until", "2000-01-01T00:00:00Z"),
        ):
            with self.subTest(field=field):
                changed = deepcopy(record)
                changed["receipts"][0][field] = value
                result = self.verify_record(changed)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(changed["receipts"][0]["scenario"], result.stderr)
        changed = deepcopy(record)
        changed["matrix_frozen_at"] = (datetime.fromisoformat(record["candidate"]["build_started_at"])
                                       + timedelta(minutes=1)).isoformat()
        result = self.verify_record(changed)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Promotion chronology", result.stderr)
        record["receipts"].pop()
        failed = self.verify_record(record)
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("Missing mandatory acceptance scenario", failed.stderr)

    def test_archived_evidence_only_replays_for_the_pinned_tag_object(self):
        record = self.accepted_record()
        def past(value):
            return (datetime.fromisoformat(value.replace("Z", "+00:00")) - timedelta(days=31)).isoformat()

        for field in ("matrix_frozen_at", "approved_at"):
            record[field] = past(record[field])
        for field in ("build_started_at", "candidate_job_started_at", "verified_at", "artifact_expires_at"):
            record["candidate"][field] = past(record["candidate"][field])
        for receipt in record["receipts"]:
            for field in ("tested_at", "valid_until"):
                receipt[field] = past(receipt[field])
            if "uninstall_observations" in receipt:
                window = receipt["uninstall_observations"]["signed_out_window"]
                for field in ("started_at", "finished_at"):
                    window[field] = past(window[field])
        rejected = self.verify_record(record)
        self.assertNotEqual(rejected.returncode, 0)
        self.assertIn("Acceptance evidence is stale", rejected.stderr)
        replay = self.verify_record(record, "-VerifyExisting")
        self.assertEqual(replay.returncode, 0, replay.stderr)
        replaced = self.verify_record(record, "-VerifyExisting", tag_object="e" * 40)
        self.assertNotEqual(replaced.returncode, 0)
        self.assertIn("exact stable tag", replaced.stderr)

    def test_current_records_require_both_recovery_archive_pins_and_legacy_replay_allows_neither(self):
        record = self.accepted_record()
        recovery = record["recovery_setup"]
        for field in ("artifact_sha256", "sums_sha256"):
            for options in ((), ("-VerifyExisting",)):
                with self.subTest(field=field, options=options):
                    pin = recovery.pop(field)
                    rejected = self.verify_record(record, *options)
                    self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                    self.assertIn(f"Missing recovery archive digest: {field}.", rejected.stderr)
                    recovery[field] = "A" * 64
                    rejected = self.verify_record(record, *options)
                    self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                    self.assertIn(f"Missing recovery archive digest: {field}.", rejected.stderr)
                    recovery[field] = pin
        for field in ("artifact_sha256", "sums_sha256", *RECOVERY_PROVENANCE_FIELDS):
            del recovery[field]
        self.assertNotEqual(self.verify_record(record).returncode, 0)
        replay = self.verify_record(record, "-VerifyExisting")
        self.assertEqual(replay.returncode, 0, replay.stderr)

    def test_current_records_require_recovery_provenance_and_legacy_replay_allows_none(self):
        record = self.accepted_record()
        recovery = record["recovery_setup"]
        for field in RECOVERY_PROVENANCE_FIELDS:
            with self.subTest(field=field):
                pin = recovery.pop(field)
                self.assertNotEqual(self.verify_record(record).returncode, 0)
                self.assertNotEqual(self.verify_record(record, "-VerifyExisting").returncode, 0)
                recovery[field] = pin
        for field in RECOVERY_PROVENANCE_FIELDS:
            del recovery[field]
        self.assertNotEqual(self.verify_record(record).returncode, 0)
        replay = self.verify_record(record, "-VerifyExisting")
        self.assertEqual(replay.returncode, 0, replay.stderr)

    def test_clean_install_requires_post_sign_in_evidence_when_setup_requests_restart(self):
        record = self.accepted_record()
        scenario = "windows-10-offline-clean-no-egress"
        receipt = next(receipt for receipt in record["receipts"] if receipt["scenario"] == scenario)
        receipt.update(setup_exit_code=3010, reboot_required=True)
        rejected = self.verify_record(record)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Restart evidence is incomplete: {scenario}", rejected.stderr)
        receipt["reboot"] = "verified-after-sign-in"
        accepted = self.verify_record(record)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        for field, value in (("reboot_required", False), ("reboot_required", "true"), ("setup_exit_code", 7)):
            with self.subTest(field=field, value=value):
                before = receipt[field]
                receipt[field] = value
                rejected = self.verify_record(record, "-VerifyExisting")
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
                receipt[field] = before
        for token in ("3010.0", "3.01e3", "-0", '"3010"'):
            with self.subTest(token=token):
                raw = json.dumps(record).replace('"setup_exit_code": 3010', f'"setup_exit_code": {token}')
                rejected = self.verify_record(raw)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
        receipt.update(setup_exit_code=0, reboot="not-required")
        rejected = self.verify_record(record)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Restart evidence is incomplete: {scenario}", rejected.stderr)
        receipt["reboot"] = "verified-after-sign-in"
        accepted = self.verify_record(record)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)

    def test_clean_install_refusal_requires_exit_seven_without_restart(self):
        record = self.accepted_record()
        scenario = "windows-11-light-missing-offline"
        receipt = next(receipt for receipt in record["receipts"] if receipt["scenario"] == scenario)
        accepted = self.verify_record(record)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        for field, value in (("setup_exit_code", 0), ("reboot_required", True), ("reboot", "verified-after-sign-in")):
            with self.subTest(field=field):
                before = receipt[field]
                receipt[field] = value
                rejected = self.verify_record(record)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
                receipt[field] = before
        del receipt["setup_exit_code"]
        partial = self.verify_record(record, "-VerifyExisting")
        self.assertNotEqual(partial.returncode, 0, partial.stdout)
        self.assertIn(scenario, partial.stderr)
        del receipt["reboot_required"]
        missing = self.verify_record(record)
        self.assertNotEqual(missing.returncode, 0, missing.stdout)
        self.assertIn(scenario, missing.stderr)
        archived = self.verify_record(record, "-VerifyExisting")
        self.assertEqual(archived.returncode, 0, archived.stderr)

    def test_upgrade_setup_validates_success_refusal_and_restart_after_injected_failure(self):
        record = self.accepted_record()
        for scenario, fields, expected_error in (
            ("upgrade-same-owner", {"setup_exit_code": 9}, "Setup did not complete installation"),
            ("recovery-upgrade-compatible", {"setup_exit_code": 3010, "reboot_required": True}, "Restart evidence is incomplete"),
            ("upgrade-different-owner", {"setup_exit_code": 0}, "Expected the pre-installation refusal"),
            ("upgrade-task-failure", {"setup_exit_code": 9}, "Setup did not complete installation"),
            ("upgrade-incomplete-intent", {"setup_exit_code": 65535}, "Setup did not complete installation"),
            ("upgrade-task-failure", {"setup_exit_code": 3010, "reboot": "verified-after-sign-in"}, "Restart evidence is incomplete"),
            ("upgrade-incomplete-intent", {"setup_exit_code": 0, "reboot_required": True}, "Restart evidence is incomplete"),
            ("upgrade-task-failure", {"setup_exit_code": 65536}, "Invalid or missing Setup exit code and reboot flag"),
            ("upgrade-incomplete-intent", {"outcome": "scenario-verified"}, "Incorrect acceptance conditions"),
            ("upgrade-task-failure", {"outcome": "scenario-verified"}, "Incorrect acceptance conditions"),
        ):
            with self.subTest(scenario=scenario, fields=fields):
                changed = deepcopy(record)
                receipt = next(receipt for receipt in changed["receipts"] if receipt["scenario"] == scenario)
                receipt.update(fields)
                rejected = self.verify_record(changed)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(expected_error, rejected.stderr)
                self.assertIn(scenario, rejected.stderr)
        receipts = {receipt["scenario"]: receipt for receipt in record["receipts"]}
        receipts["upgrade-same-owner"].update(setup_exit_code=3010, reboot_required=True, reboot="verified-after-sign-in")
        receipts["upgrade-incomplete-intent"].update(setup_exit_code=0, reboot_required=True, reboot="verified-after-sign-in")
        receipts["upgrade-task-failure"].update(setup_exit_code=3010, reboot_required=True, reboot="verified-after-sign-in")
        accepted = self.verify_record(record)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)

    def test_archived_legacy_outcomes_and_uninstall_account_still_verify(self):
        record = self.accepted_record()
        receipts = {receipt["scenario"]: receipt for receipt in record["receipts"]}
        legacy = deepcopy(record)
        legacy_receipts = {receipt["scenario"]: receipt for receipt in legacy["receipts"]}
        legacy_receipts["upgrade-incomplete-intent"]["outcome"] = "scenario-verified"
        legacy_receipts["upgrade-task-failure"].update(outcome="scenario-verified", setup_exit_code=9)
        legacy_receipts["uninstall-other-profile"].update(original_account="standard-user", elevation="none")
        del legacy_receipts["uninstall-other-profile"]["effective_uninstaller_account"]
        del legacy_receipts["uninstall-other-profile"]["uninstall_observations"]
        archived = self.verify_record(legacy, "-VerifyExisting")
        self.assertEqual(archived.returncode, 0, archived.stderr)

        receipts["upgrade-task-failure"]["setup_exit_code"] = 9
        rejected = self.verify_record(record, "-VerifyExisting")
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("Setup did not complete installation: upgrade-task-failure", rejected.stderr)

        del receipts["upgrade-task-failure"]["setup_exit_code"]
        del receipts["upgrade-task-failure"]["reboot_required"]
        rejected = self.verify_record(record, "-VerifyExisting")
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("Invalid or missing Setup exit code and reboot flag: upgrade-task-failure", rejected.stderr)

    def test_recovery_requires_matching_before_and_after_observations(self):
        record = self.accepted_record()
        scenario = "recovery-upgrade-compatible"
        field = "recovery_observations"
        inputs = self.preparation_inputs(record)
        report_path = Path(inputs["ReportsDirectory"]) / f"{scenario}.json"
        original = json.loads(report_path.read_text(encoding="utf-8"))
        for stage, key, replacement in (
            ("after", "profile_sha256", "9" * 64),
            ("after", "bindings_sha256", "9" * 64),
            ("after", "policy_owner_sha256", "9" * 64),
            ("after", "task_authority_sha256", "9" * 64),
            ("after", "policy_backend_sha256", "9" * 64),
            ("before", "manifest_sha256", "9" * 64),
            ("after", "setup_sha256", "9" * 64),
            ("after", "backend_sha256", "9" * 64),
            ("after", "manifest_commit", "d" * 40),
            ("after", "manifest_installer_version", "0.2.2.0"),
            ("after", "payload_verified", False),
            ("after", "tasks_enabled", "true"),
        ):
            with self.subTest(stage=stage, key=key):
                changed = deepcopy(record)
                receipt = next(r for r in changed["receipts"] if r["scenario"] == scenario)
                receipt[field][stage][key] = replacement
                rejected = self.verify_record(changed)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
                self.assertIn(key, rejected.stderr)

        unchanged = deepcopy(record)
        observations = next(r[field] for r in unchanged["receipts"] if r["scenario"] == scenario)
        for key in ("manifest_sha256", "app_sha256", "backend_sha256"):
            unchanged["recovery_setup"][key] = observations["after"][key] = observations["before"][key]
        for key in ("policy_app_sha256", "policy_backend_sha256"):
            observations["after"][key] = observations["before"][key]
        rejected = self.verify_record(unchanged)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("Recovery kept the candidate manifest", rejected.stderr)
        valid_manifest = original[field]["after"]["manifest_sha256"]
        unchanged["recovery_setup"]["manifest_sha256"] = observations["after"]["manifest_sha256"] = valid_manifest
        accepted_reused_binaries = self.verify_record(unchanged)
        self.assertEqual(accepted_reused_binaries.returncode, 0, accepted_reused_binaries.stderr)

        raw = deepcopy(original)
        raw[field]["after"]["payload_verified"] = False
        report_path.write_text(json.dumps(raw), encoding="utf-8")
        output = self.root / "draft-invalid-recovery.json"
        invalid = self.prepare_record(inputs, output)
        self.assertNotEqual(invalid.returncode, 0, invalid.stdout)
        self.assertIn("payload_verified", invalid.stderr)
        self.assertFalse(output.exists())

        raw.pop(field)
        report_path.write_text(json.dumps(raw), encoding="utf-8")
        missing = self.prepare_record(inputs, output)
        self.assertNotEqual(missing.returncode, 0, missing.stdout)
        self.assertIn("Missing recovery observations", missing.stderr)
        self.assertFalse(output.exists())

        receipt = next(r for r in record["receipts"] if r["scenario"] == scenario)
        del receipt[field]
        incomplete = self.verify_record(record, "-VerifyExisting")
        self.assertNotEqual(incomplete.returncode, 0, incomplete.stdout)
        self.assertIn("Missing recovery observations", incomplete.stderr)
        for key in ("manifest_sha256", "app_sha256", "backend_sha256"):
            del record["recovery_setup"][key]
        self.assertNotEqual(self.verify_record(record).returncode, 0)
        archived = self.verify_record(record, "-VerifyExisting")
        self.assertEqual(archived.returncode, 0, archived.stderr)

    def test_uninstall_checks_the_effective_account_for_alternate_elevation(self):
        record = self.accepted_record()
        receipt = next(receipt for receipt in record["receipts"] if receipt["scenario"] == "uninstall-other-profile")
        self.assertEqual(receipt["elevation"], "alternate-account")
        receipt["effective_uninstaller_account"] = "installed-owner"
        for options in ((), ("-VerifyExisting",)):
            with self.subTest(options=options):
                rejected = self.verify_record(record, *options)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn("uninstall-other-profile", rejected.stderr)
                self.assertIn("effective_uninstaller_account", rejected.stderr)

        del receipt["effective_uninstaller_account"]
        rejected = self.verify_record(record)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("uninstall-other-profile", rejected.stderr)
        self.assertIn("effective_uninstaller_account", rejected.stderr)

    def test_uninstall_observations_verify_exact_target_actors_payload_and_preservation(self):
        record = self.accepted_record()
        scenario = "uninstall-other-profile"
        receipt = next(row for row in record["receipts"] if row["scenario"] == scenario)
        field = "uninstall_observations"
        proof = receipt[field]
        inputs = self.preparation_inputs(record)
        reports = Path(inputs["ReportsDirectory"])
        report = reports / f"{scenario}.json"
        original = json.loads(report.read_bytes())
        output = self.root / "draft.json"

        del receipt[field]
        rejected = self.verify_record(record)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Missing uninstall observations: {scenario}", rejected.stderr)
        accepted = self.verify_record(record, "-VerifyExisting")
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        report.write_text(json.dumps({key: value for key, value in original.items() if key != field}), encoding="utf-8")
        rejected = self.prepare_record(inputs, output)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn(f"Missing uninstall observations: {scenario}", rejected.stderr)

        receipt[field] = proof
        window = proof["signed_out_window"]
        started = datetime.fromisoformat(window["started_at"].replace("Z", "+00:00"))
        tested = datetime.fromisoformat(receipt["tested_at"])
        variants = [("missing signed-out window", json.dumps({key: value for key, value in proof.items()
                                                             if key != "signed_out_window"}))]
        for section, key, value in (
            ("unloaded_before", "account_sha256", "0" * 64),
            ("unloaded_after", "account_sha256", "0" * 64),
            ("after", "account_sha256", "0" * 64),
            ("uninstaller", "initiating_account_sha256", proof["before"]["account_sha256"]),
            ("uninstaller", "effective_account_sha256", proof["before"]["account_sha256"]),
            ("uninstaller", "effective_account_sha256", proof["uninstaller"]["initiating_account_sha256"]),
            ("unloaded_before", "loaded", True),
            ("unloaded_after", "hku_sid_present", True),
            ("unloaded_after", "hku_classes_present", "false"),
            ("before", "owned_startup_present", "a" * 64),
            ("before", "unrelated_startup_present", False),
            ("after", "unrelated_startup_present", "true"),
            ("after", "startup_name_present", True),
            ("after", "registration_removed", 1),
            ("after", "foreign_private_value", "fixture-private-observation"),
            ("after", "profile_sha256", "0" * 64),
            ("after", "bindings_sha256", "0" * 64),
            ("after", "unrelated_startup_sha256", "0" * 64),
            ("uninstaller", "manifest_sha256", "0" * 64),
            ("uninstaller", "app_sha256", "0" * 64),
            ("uninstaller", "backend_sha256", "0" * 64),
            ("uninstaller", "sha256", "A" * 64),
            ("uninstaller", "exit_code", 3010),
            ("signed_out_window", "account_sha256", "0" * 64),
            ("signed_out_window", "method", "sampled-hku"),
            ("signed_out_window", "target_logon_observed", True),
            ("signed_out_window", "evidence_sha256", "A" * 64),
            ("signed_out_window", "started_at", "2026-11-29T00:00:00-03:00"),
            ("signed_out_window", "finished_at", "2026-11-31T00:01:00Z"),
            ("signed_out_window", "finished_at", (started - timedelta(seconds=1)).isoformat()),
            ("signed_out_window", "finished_at", window["started_at"]),
            ("signed_out_window", "finished_at", (tested + timedelta(seconds=1)).isoformat()),
        ):
            changed = deepcopy(proof)
            changed[section][key] = value
            variants.append((f"{section}.{key}={value!r}", json.dumps(changed)))
        raw_proof = json.dumps(proof)
        variants.extend((
            ("missing field", raw_proof.replace('"loaded": false, ', '', 1)),
            ("wrong case", raw_proof.replace('"loaded": false', '"Loaded": false', 1)),
            ("duplicate section", raw_proof.replace('"before":', '"before": {}, "before":', 1)),
            ("duplicate field", raw_proof.replace('"loaded": false', '"loaded": true, "loaded": false', 1)),
            ("noncanonical integer", raw_proof.replace('"exit_code": 0', '"exit_code": 0.0', 1)),
        ))
        marker = "__raw_uninstall_observations__"
        receipt[field] = marker
        original[field] = marker
        for name, raw in variants:
            with self.subTest(name=name):
                report.write_text(json.dumps(original).replace(json.dumps(marker), raw), encoding="utf-8")
                rejected = self.prepare_record(inputs, output)
                self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
                self.assertIn(scenario, rejected.stderr)
                self.assertFalse(output.exists())
                archived = self.verify_record(json.dumps(record).replace(json.dumps(marker), raw), "-VerifyExisting")
                self.assertNotEqual(archived.returncode, 0, archived.stdout)
                self.assertIn(scenario, archived.stderr)

        report.write_text(json.dumps(original | {field: proof}), encoding="utf-8")
        other_report = reports / f'{record["receipts"][0]["scenario"]}.json'
        other_report.write_text(json.dumps(json.loads(other_report.read_bytes()) | {field: proof}), encoding="utf-8")
        rejected = self.prepare_record(inputs, output)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("Unexpected uninstall observations", rejected.stderr)
        self.assertFalse(output.exists())

        receipt[field] = proof
        receipt["elevation"] = "same-account"
        proof["uninstaller"]["effective_account_sha256"] = proof["uninstaller"]["initiating_account_sha256"]
        accepted = self.verify_record(record)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        record["receipts"][0][field] = proof
        rejected = self.verify_record(record, "-VerifyExisting")
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("Unexpected uninstall observations", rejected.stderr)

    def test_protected_record_requires_the_full_editor_and_uninstall_scope(self):
        record = self.accepted_record()
        for scenario, field, value in (
            ("uninstall-other-profile", "target_profile", "signed-in"),
            ("uninstall-other-profile", "original_account", "installed-owner"),
            ("uninstall-other-profile", "elevation", "none"),
            ("profile-import-json-zip", "editors", "webview2"),
            ("connection-layout-confirmation", "transports", "openrgb-surplife"),
            ("rename-keeps-output", "source", "hosted-ci"),
            ("route-change-keeps-other-outputs", "source", "hosted-ci"),
            ("upgrade-post-replacement-recovery", "reboot", "not-required"),
            ("upgrade-task-conflict", "outcome", "failed-after-replacing-task"),
        ):
            with self.subTest(scenario=scenario):
                changed = deepcopy(record)
                receipt = next(receipt for receipt in changed["receipts"] if receipt["scenario"] == scenario)
                receipt[field] = value
                result = self.verify_record(changed)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(scenario, result.stderr)
        record["receipts"] = [
            receipt for receipt in record["receipts"] if receipt["scenario"] != "route-change-keeps-other-outputs"
        ]
        result = self.verify_record(record)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("Missing mandatory acceptance scenario: route-change-keeps-other-outputs", result.stderr)

    def test_protected_record_pins_forward_recovery_from_the_candidate(self):
        record = self.accepted_record()
        for key, value in (("installer_version", VERSION), ("setup_sha256", record["candidate"]["setup_sha256"])):
            with self.subTest(recovery_pin=key):
                changed = deepcopy(record)
                changed["recovery_setup"][key] = value
                receipt = next(r for r in changed["receipts"] if r["scenario"] == "recovery-upgrade-compatible")
                observed_field = "manifest_installer_version" if key == "installer_version" else key
                receipt["recovery_observations"]["after"][observed_field] = value
                result = self.verify_record(changed)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn("Expected the exact recovery Setup digest", result.stderr)
        for key, value in (("recovery_setup_sha256", "a" * 64), ("recovery_commit", "c" * 40),
                           ("recovery_installer_version", "0.2.4.0"),
                           ("previous_setup_sha256", record["baseline_setup_sha256"])):
            with self.subTest(recovery_receipt=key):
                changed = deepcopy(record)
                receipt = next(r for r in changed["receipts"] if r["scenario"] == "recovery-upgrade-compatible")
                receipt[key] = value
                result = self.verify_record(changed)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn("recovery-upgrade-compatible", result.stderr)

    def test_protected_record_rejects_candidate_offline_setup_as_forward_recovery(self):
        record = self.accepted_record()
        offline_hash = record["candidate"]["offline_setup_sha256"]
        record["recovery_setup"]["setup_sha256"] = offline_hash
        receipt = next(r for r in record["receipts"] if r["scenario"] == "recovery-upgrade-compatible")
        receipt["recovery_setup_sha256"] = offline_hash
        receipt["recovery_observations"]["after"]["setup_sha256"] = offline_hash
        for options in ((), ("-VerifyExisting",)):
            with self.subTest(options=options):
                result = self.verify_record(record, *options)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn("Expected the exact recovery Setup digest", result.stderr)

    def test_protected_record_rejects_malformed_exact_values(self):
        record = self.accepted_record()
        for field, value in (
            ("stable_upgrade_recovery_verified", "true"),
            ("stable_upgrade_recovery_verified", [True]),
            ("stable_upgrade_recovery_verified", False),
            ("offline_setup_lifecycle_verified", [True]),
            ("offline_setup_lifecycle_verified", False),
            ("native_editor_stand_verified", False),
            ("native_editor_stand_verified", "true"),
            ("native_editor_stand_verified", [True]),
            ("install_manifest_sha256", record["candidate"]["install_manifest_sha256"] + "\n"),
            ("build_receipt_sha256", [record["candidate"]["build_receipt_sha256"]]),
            ("build_receipt_sha256", record["candidate"]["build_receipt_sha256"] + "\n"),
        ):
            with self.subTest(field=field, value=value):
                changed = deepcopy(record)
                changed["candidate"][field] = value
                for options in ((), ("-VerifyExisting",)):
                    result = self.verify_record(changed, *options)
                    self.assertNotEqual(result.returncode, 0, result.stdout)
        for key, value in (("schema", "1"), ("candidate", [record["candidate"]])):
            with self.subTest(field=key):
                result = self.verify_record(record | {key: value})
                self.assertNotEqual(result.returncode, 0, result.stdout)
        legacy = deepcopy(record)
        del legacy["candidate"]["offline_setup_lifecycle_verified"]
        rejected = self.verify_record(legacy)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("lacks verified Offline Setup lifecycle evidence", rejected.stderr)
        archived = self.verify_record(legacy, "-VerifyExisting")
        self.assertEqual(archived.returncode, 0, archived.stderr)
        legacy = deepcopy(record)
        del legacy["candidate"]["native_editor_stand_verified"]
        rejected = self.verify_record(legacy)
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout)
        self.assertIn("lacks verified native editor stand evidence", rejected.stderr)
        archived = self.verify_record(legacy, "-VerifyExisting")
        self.assertEqual(archived.returncode, 0, archived.stderr)
        del record["candidate"]["build_receipt_sha256"]
        result = self.verify_record(record)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("build_receipt_sha256", result.stderr)

    def test_prior_untested_production_publish_command_stops_before_github(self):
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File", str(PUBLISHER),
                                 "-Directory", str(self.output), "-Tag", "v0.2.2", "-Commit", COMMIT,
                                 "-Repository", "376east/prismestra", "-TagObject", TAG_OBJECT,
                                 "-SumsSha256", self.inputs["SumsSha256"], "-RunId", "20"],
                                capture_output=True, text=True, timeout=30)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("requires the protected candidate and acceptance record", result.stderr)

    def test_archived_publication_replay_reads_only_and_needs_no_build_artifact(self):
        record = self.accepted_record()
        path = self.root / "protected.json"
        script = r"""
            function global:Invoke-WebRequest { throw 'Unexpected reserve download during publication replay.' }
            function global:gh {
                $global:LASTEXITCODE = 0
                $route = $args.Where({ $_ -clike 'repos/*' }, 'First')[0]
                $record = Get-Content -LiteralPath $env:FIXTURE_RECORD -Raw | ConvertFrom-Json
                $candidate = $record.candidate
                $repo = 'repos/376east/prismestra'
                if ($args[0] -cne 'api' -or $route -clike '*/actions/*' -or
                    'POST' -cin $args -or 'PATCH' -cin $args -or 'DELETE' -cin $args) {
                    throw "Unexpected GitHub command: $args"
                }
                switch -Exact ($route) {
                    "$repo/releases" { return '55' }
                    "$repo/releases/tags/v0.2.2" {
                        return (@{id=55;tag_name='v0.2.2';draft=$false;prerelease=$false} | ConvertTo-Json)
                    }
                    "$repo/git/ref/tags/v0.2.2" { return $record.tag_object }
                    "$repo/git/tags/$($record.tag_object)" {
                        return (@{sha=$record.tag_object;object=@{type='commit';sha=$candidate.commit}} | ConvertTo-Json)
                    }
                    "$repo/releases/55" {
                        $marker = "<!-- Prismestra release run 20, commit $($candidate.commit), tag $($record.tag_object), attempt 2, artifact 30 sha256:$($candidate.artifact_sha256) -->"
                        $body = @("Setup SHA-256: $($candidate.setup_sha256)",
                                  "Offline Setup SHA-256: $($candidate.offline_setup_sha256)", $marker) -join [Environment]::NewLine
                        $lightDigest = if ($env:FIXTURE_BAD_ASSET -ceq 'true') { '0' * 64 } else { $candidate.setup_sha256 }
                        return (@{
                            id=55;tag_name='v0.2.2';draft=$false;prerelease=$false;name='Prismestra 0.2.2'
                            html_url='https://github.com/376east/prismestra/releases/tag/v0.2.2';body=$body
                            assets=@(
                                @{name='Prismestra-Setup-0.2.2.0-x64.exe';state='uploaded';digest="sha256:$lightDigest"}
                                @{name='Prismestra-Setup-Offline-0.2.2.0-x64.exe';state='uploaded';digest="sha256:$($candidate.offline_setup_sha256)"}
                                @{name='Prismestra-Sources-0.2.2.0.zip';state='uploaded';digest="sha256:$($candidate.sources_sha256)"}
                            )
                        } | ConvertTo-Json -Depth 5)
                    }
                    default { throw "Unexpected GitHub read: $route" }
                }
            }
            $pins = @{
                PromotionRecordPath = $env:FIXTURE_RECORD; OutputDirectory = $env:FIXTURE_OUTPUT
                Tag = 'v0.2.2'; Commit = $env:FIXTURE_COMMIT; TagObject = $env:FIXTURE_TAG
            }
            switch -Exact ($env:FIXTURE_RESERVE_MODE) {
                'local' { $pins.ReserveArchive = $env:FIXTURE_RESERVE }
                'url' { $pins.ReserveUrl = [string]$env:FIXTURE_RESERVE }
            }
            & $env:FIXTURE_PROMOTER @pins
        """
        env = {
            **os.environ, "FIXTURE_PROMOTER": str(PROMOTER), "FIXTURE_RECORD": str(path),
            "FIXTURE_COMMIT": COMMIT, "FIXTURE_TAG": TAG_OBJECT,
        }
        legacy = deepcopy(record)
        del legacy["candidate"]["build_receipt_sha256"]
        del legacy["candidate"]["offline_setup_lifecycle_verified"]
        del legacy["candidate"]["native_editor_stand_verified"]
        for receipt in legacy["receipts"]:
            receipt.pop("setup_exit_code", None)
            receipt.pop("reboot_required", None)
            if receipt["scenario"] in ("upgrade-incomplete-intent", "upgrade-task-failure"):
                receipt["outcome"] = "scenario-verified"
        cases = (
            (record, "none", "", False),
            (legacy, "none", "", False),
            (legacy, "local", str(self.root / "missing-reserve.zip"), False),
            (legacy, "url", "", False),
            (legacy, "url", "invalid reserve URL", False),
            (legacy, "url", "https://reserve.example.invalid/candidate.zip", False),
            (legacy, "url", "https://reserve.example.invalid/candidate.zip", True),
        )
        for index, (protected, reserve_mode, reserve, bad_asset) in enumerate(cases):
            with self.subTest(has_build_receipt="build_receipt_sha256" in protected["candidate"],
                              reserve_mode=reserve_mode, reserve=reserve, bad_asset=bad_asset):
                output = self.root / f"unused-{index}"
                path.write_text(json.dumps(protected))
                result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                        capture_output=True, text=True, timeout=30, env=env | {
                                            "FIXTURE_OUTPUT": str(output),
                                            "FIXTURE_RESERVE_MODE": reserve_mode, "FIXTURE_RESERVE": reserve,
                                            "FIXTURE_BAD_ASSET": str(bad_asset).lower(),
                                        })
                if bad_asset:
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertIn("Published release asset does not match the verified candidate", result.stderr)
                else:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn("https://github.com/376east/prismestra/releases/tag/v0.2.2", result.stdout)
                self.assertFalse(output.exists())

    def test_payload_digest_and_live_baseline_block_the_draft_before_any_mutation(self):
        record = self.accepted_record()
        path = self.root / "protected.json"

        def seal(protected):
            draft = json.dumps({key: value for key, value in protected.items() if key != "tag_object"},
                               separators=(",", ":")).encode()
            path.write_bytes(draft[:-1] + f',"tag_object":"{TAG_OBJECT}"}}'.encode())
            return sha256(draft).hexdigest()

        approved_pin = seal(record)
        script = r"""
            function global:git {
                $global:LASTEXITCODE = 0
                if ($args[0] -ceq 'cat-file') { return 'tag' }
                if ($args[0] -ceq 'rev-parse') { return $env:FIXTURE_TAG, $env:FIXTURE_COMMIT, $env:FIXTURE_COMMIT }
                throw "Unexpected Git command: $args"
            }
            function global:Invoke-WebRequest {
                param([uri]$Uri, [int]$MaximumRedirection, [int]$TimeoutSec, [string]$OutFile, [string]$Method = 'GET')
                if ($Uri.AbsoluteUri -cne 'https://reserve.example.invalid/stable.zip' -or $Method -ne 'GET' -or
                    !$PSBoundParameters.ContainsKey('MaximumRedirection') -or $MaximumRedirection -ne 0 -or
                    ![IO.File]::Exists($OutFile) -or [IO.FileInfo]::new($OutFile).Length -ne 0) {
                    throw 'Unexpected reserve download arguments.'
                }
                [IO.File]::WriteAllText($env:FIXTURE_DOWNLOAD_WITNESS, $OutFile)
                if ($env:FIXTURE_FAIL_DOWNLOAD -ceq 'true') {
                    [IO.File]::WriteAllText($OutFile, 'synthetic truncated download')
                    throw 'Fixture reserve GET failed after writing partial bytes.'
                }
                [IO.File]::Copy($env:FIXTURE_ARCHIVE, $OutFile, $true)
            }
            function global:gh {
                $global:LASTEXITCODE = 0
                if ($env:FIXTURE_NOTES_OUT -and $args[0] -ceq 'release' -and $args[1] -ceq 'create') {
                    [IO.File]::WriteAllText($env:FIXTURE_NOTES_OUT, $args[$args.IndexOf('--notes') + 1])
                    throw 'Fixture captured generated draft notes.'
                }
                $route = $args.Where({ $_ -clike 'repos/*' }, 'First')[0]
                $repo = 'repos/376east/prismestra'
                if ($args[0] -cne 'api' -or 'POST' -cin $args -or 'PATCH' -cin $args -or 'DELETE' -cin $args) {
                    throw "Unexpected GitHub mutation: $args"
                }
                switch -Exact ($route) {
                    "$repo/git/ref/tags/v0.2.2" { return $env:FIXTURE_TAG }
                    "$repo/git/tags/$env:FIXTURE_TAG" {
                        return @{sha=$env:FIXTURE_TAG;tag='v0.2.2';message=$env:FIXTURE_TAG_MESSAGE;
                            tagger=@{date=$env:FIXTURE_TAGGER_DATE};object=@{type='commit';sha=$env:FIXTURE_COMMIT}} |
                            ConvertTo-Json -Depth 4
                    }
                    "$repo/git/ref/heads/master" { return $env:FIXTURE_COMMIT }
                    "$repo/actions/workflows/windows.yml/runs" { return 'success' }
                    "$repo/releases" {
                        if ($args[-1].EndsWith('.tag_name')) { return 'v0.2.1' }
                    }
                    "$repo/releases/latest" {
                        # Same tag label and URL are insufficient if the Light digest changed.
                        $pin = Get-Content -LiteralPath $env:FIXTURE_BASELINE -Raw | ConvertFrom-Json
                        $digest = if ($env:FIXTURE_NOTES_OUT) { $pin.sha256 } else { 'e' * 64 }
                        $asset = @{name=$pin.file;state='uploaded';digest="sha256:$digest";
                            browser_download_url=$pin.source;size=$pin.size}
                        $tag = 'v' + $pin.version.Substring(0, $pin.version.Length - 2)
                        return @{tag_name=$tag;draft=$false;prerelease=$false;assets=@($asset)} | ConvertTo-Json -Depth 4
                    }
                    default { throw "Unexpected GitHub read: $route" }
                }
            }
            $pins = @{
                Tag = 'v0.2.2'; Commit = $env:FIXTURE_COMMIT; TagObject = $env:FIXTURE_TAG
                PromotionRecordPath = $env:FIXTURE_RECORD
            }
            if ($env:FIXTURE_RESERVE_URL) {
                & $env:FIXTURE_PROMOTER @pins -ReserveUrl $env:FIXTURE_RESERVE_URL -OutputDirectory $env:FIXTURE_OUTPUT
            }
            elseif ($env:FIXTURE_RESERVE) {
                & $env:FIXTURE_PROMOTER @pins -ReserveArchive $env:FIXTURE_RESERVE -OutputDirectory $env:FIXTURE_OUTPUT
            }
            else {
                & $env:FIXTURE_PUBLISHER @pins -Directory $env:FIXTURE_OUTPUT `
                    -Repository 376east/prismestra -SumsSha256 $env:FIXTURE_SUMS -RunId 20
            }
        """
        env = {
            **os.environ, "FIXTURE_PUBLISHER": str(PUBLISHER), "FIXTURE_PROMOTER": str(PROMOTER),
            "FIXTURE_RECORD": str(path), "FIXTURE_COMMIT": COMMIT,
            "FIXTURE_TAG": TAG_OBJECT, "FIXTURE_SUMS": self.inputs["SumsSha256"],
            "FIXTURE_TAG_MESSAGE": f"Fixture stable release\n\n{DRAFT_PIN}: {approved_pin}\n",
            "FIXTURE_TAGGER_DATE": (datetime.fromisoformat(record["approved_at"]) + timedelta(seconds=1)).isoformat(),
            "FIXTURE_BASELINE": str(VERIFIER.with_name("stable-upgrade-baseline.lock.json")),
            "FIXTURE_ARCHIVE": str(self.archive), "FIXTURE_RESERVE_URL": "", "FIXTURE_RESERVE": "",
        }
        direct = self.output / "candidate"
        from_reserve = self.root / "from-reserve"
        invalid_reserve = self.root / "invalid-reserve.zip"
        invalid_reserve.write_bytes(self.archive.read_bytes() + b"tampered")
        for output, reserve, expected_error in (
            (direct, "", "live stable upgrade baseline changed"),
            (from_reserve, str(self.archive), "live stable upgrade baseline changed"),
            (self.root / "from-bad-reserve", str(invalid_reserve), "artifact ZIP SHA-256 differs"),
        ):
            with self.subTest(reserve=reserve):
                result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                        capture_output=True, text=True, timeout=30, env=env | {
                    "FIXTURE_OUTPUT": str(output), "FIXTURE_RESERVE": reserve,
                })
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(expected_error, result.stderr)
                self.assertNotIn("Unexpected GitHub mutation", result.stderr)
        self.assertEqual((from_reserve / "candidate" / f"Prismestra-Setup-{VERSION}-x64.exe").read_bytes(),
                         self.setup)
        downloads = self.root / "downloads"
        downloads.mkdir()
        valid_url = "https://reserve.example.invalid/stable.zip"
        for mode, url, fail_get, expected in (
            ("url-reserve", valid_url, False, "live stable upgrade baseline changed"),
            ("failed-get", valid_url, True, "Could not download the protected reserve ZIP"),
            ("invalid-url", valid_url.replace("https:", "http:"), False, "Expected a protected direct HTTPS reserve URL"),
        ):
            with self.subTest(mode=mode):
                output = self.root / mode
                witness = self.root / f"{mode}-get.txt"
                result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                        capture_output=True, text=True, timeout=30, env=env | {
                    "FIXTURE_OUTPUT": str(output), "FIXTURE_RESERVE_URL": url,
                    "FIXTURE_FAIL_DOWNLOAD": str(fail_get).lower(), "FIXTURE_DOWNLOAD_WITNESS": str(witness),
                    "TMPDIR": str(downloads), "TEMP": str(downloads), "TMP": str(downloads),
                })
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(expected, result.stderr)
                self.assertNotIn("Unexpected GitHub mutation", result.stderr)
                if mode != "invalid-url":
                    downloaded = Path(witness.read_text(encoding="utf-8"))
                    self.assertEqual(downloaded.parent.resolve(), downloads.resolve())
                    self.assertFalse(downloaded.exists())
                else:
                    self.assertFalse(witness.exists())
                if mode == "url-reserve":
                    self.assertEqual((output / "candidate" / self.setup_name).read_bytes(), self.setup)
                else:
                    self.assertFalse(output.exists())
                self.assertEqual(list(downloads.iterdir()), [])
        replacement = deepcopy(record)
        replacement_artifact = {"artifact_id": "31", "artifact_sha256": sha256(b"replacement ZIP").hexdigest()}
        replacement["candidate"].update(replacement_artifact)
        for receipt in replacement["receipts"]:
            receipt.update(replacement_artifact)
        accepted = self.verify_record(replacement)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        self.assertNotEqual(seal(replacement), approved_pin)
        output = self.root / "from-replacement"
        witness = self.root / "replacement-get.txt"
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                capture_output=True, text=True, timeout=30, env=env | {
                                    "FIXTURE_OUTPUT": str(output), "FIXTURE_RESERVE_URL": valid_url,
                                    "FIXTURE_DOWNLOAD_WITNESS": str(witness),
                                })
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("pins a different approved promotion draft", result.stderr)
        self.assertFalse(witness.exists())
        self.assertFalse(output.exists())

        record["candidate"]["build_receipt_sha256"] = "0" * 64
        new_pin = seal(record)
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                capture_output=True, text=True, timeout=30, env=env | {
                                    "FIXTURE_OUTPUT": str(direct), "FIXTURE_TAG_MESSAGE": f"{DRAFT_PIN}: {new_pin}",
                                })
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("Publication payload differs from the protected candidate", result.stderr)

        shutil.rmtree(self.output)
        replies, proof = self.release_minimum_fixture()
        verified = self.verify_release_minimum(replies, proof)
        self.assertEqual(verified.returncode, 0, verified.stderr)
        receipt = json.loads((self.output / "promotion-candidate-receipt.json").read_bytes())
        minimum = {"schema": 2, "tag": "v0.2.2", "candidate": receipt,
                   "approved_at": datetime.now(timezone.utc).isoformat()}
        notes = self.root / "generated-notes.md"
        for candidate_pins, error in (
            (receipt | {"release_minimum_sha256": "0" * 64}, "Release minimum evidence in the candidate archive differs"),
            (receipt, "Fixture captured generated draft notes"),
        ):
            with self.subTest(minimum_notes=error):
                new_pin = seal(minimum | {"candidate": candidate_pins})
                result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
                                        capture_output=True, text=True, timeout=30, env=env | {
                    "FIXTURE_OUTPUT": str(direct), "FIXTURE_TAG_MESSAGE": f"{DRAFT_PIN}: {new_pin}",
                    "FIXTURE_TAGGER_DATE": (datetime.fromisoformat(minimum["approved_at"]) + timedelta(seconds=1)).isoformat(),
                    "FIXTURE_NOTES_OUT": str(notes),
                })
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn(error, result.stderr)
                self.assertEqual(notes.exists(), candidate_pins == receipt)
        body = notes.read_text(encoding="utf-8")
        self.assertTrue(body.startswith("**[Download Windows Setup]("))
        self.assertIn("· [Windows 10 / 11 (x64)](", body)
        self.assertIn("[Offline Setup](https://github.com/", body)
        self.assertIn("[Device compatibility](https://376east.github.io/prismestra/devices/)", body)
        self.assertNotIn("### Verified", body)
        self.assertNotIn("### Deferred", body)
        self.assertIn(
            "<!-- Prismestra candidate digests\n"
            f"Setup SHA-256: {receipt['setup_sha256']}\n"
            f"Offline Setup SHA-256: {receipt['offline_setup_sha256']}\n-->",
            body,
        )
        self.assertTrue(body.endswith(f"<!-- Prismestra release run 20, commit {COMMIT}, tag {TAG_OBJECT}, "
                                      f"attempt 2, artifact 30 sha256:{receipt['artifact_sha256']} -->"))


if __name__ == "__main__":
    unittest.main()
