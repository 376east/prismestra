"""Verify that the hosted dispatcher selects the exact existing installer scenario."""

from pathlib import Path
import unittest
from unittest.mock import patch

import release_minimum as minimum


class InstallationRouting(unittest.TestCase):
    env = {"RUNNER_ENVIRONMENT": "github-hosted", "GITHUB_ACTIONS": "true", "RUNNER_TEMP": "tmp",
           "GITHUB_SHA": "a" * 40, "SUMS_SHA256": "b" * 64}

    def test_requires_disposable_host_before_touching_candidate(self):
        with patch.object(minimum, "verify") as verify:
            with self.assertRaisesRegex(ValueError, "disposable hosted runner"):
                minimum.run_windows_scenario(self.env | {"RUNNER_ENVIRONMENT": "self-hosted"})
            verify.assert_not_called()

    def test_dispatches_exact_variant_and_pinned_upgrade(self):
        candidate = {"Setup": "light.exe", "SetupSha256": "light-hash", "ManifestSha256": "light-manifest",
                     "OfflineSetup": "offline.exe", "OfflineSetupSha256": "offline-hash",
                     "OfflineManifestSha256": "offline-manifest"}
        pin = minimum.baseline()
        for scenario, setup, digest, manifest in (
            ("light-launch", "light.exe", "light-hash", "light-manifest"),
            ("offline-launch", "offline.exe", "offline-hash", "offline-manifest"),
            ("stable-upgrade", "light.exe", "light-hash", "light-manifest"),
        ):
            with (self.subTest(scenario=scenario), patch.object(minimum, "verify", return_value=candidate),
                  patch.object(minimum, "fetch", return_value=Path("baseline.exe")) as fetch,
                  patch.object(minimum.subprocess, "run") as run):
                minimum.run_windows_scenario(self.env | {"RELEASE_TEST": scenario})
                command = run.call_args.args[0]
                self.assertIn("-DisposableRunner", command)
                self.assertEqual(command[command.index("-Installer") + 1], setup)
                self.assertEqual(command[command.index("-ManifestSha256") + 1], manifest)
                if scenario == "stable-upgrade":
                    fetch.assert_called_once_with(Path("tmp"), pin["file"], pin["source"], pin["sha256"], pin["size"])
                    self.assertEqual(command[4].name, "test_offline_setup.ps1")
                    self.assertEqual(command[-6:], ["-Sha256", digest, "-PreviousInstaller", "baseline.exe",
                                                    "-Lightweight", "-MinimumUpgrade"])
                else:
                    fetch.assert_not_called()
                    self.assertEqual(command[4].name, "test_standard_user.ps1")
                    self.assertEqual(command[-2:], ["-InstallerSha256", digest])


if __name__ == "__main__":
    unittest.main()
