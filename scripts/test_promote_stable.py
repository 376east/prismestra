"""Exercise the protected publication entry point without publishing a release."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import promote_stable as release


class ProtectedPublish(unittest.TestCase):
    def test_checks_checkout_and_does_not_inherit_secret_inputs(self):
        with TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            workspace = root / "trusted"
            workspace.mkdir()
            env = {"GITHUB_WORKSPACE": str(workspace), "RUNNER_TEMP": str(root), "GITHUB_SHA": "a" * 40,
                   "RELEASE_TAG": "v1.2.3", "RELEASE_TAG_OBJECT": "b" * 40, "RELEASE_COMMIT": "c" * 40,
                   "PROMOTION_RECORD": '{"schema":2}', "USE_RESERVE": "true", "RESERVE_ARCHIVE_URL": "fixture",
                   "GH_TOKEN": "fixture-github"}

            def execute(command, *, cwd, env, check):
                self.assertTrue(check)
                self.assertNotIn("PROMOTION_RECORD", env)
                self.assertNotIn("RESERVE_ARCHIVE_URL", env)
                self.assertEqual(env["GH_TOKEN"], "fixture-github")
                if command[0] == "pwsh":
                    record = command[command.index("-PromotionRecordPath") + 1]
                    self.assertEqual(record.read_bytes(), b'{"schema":2}')
                    self.assertEqual(cwd, record.parent / "checkout")
                    self.assertEqual(command[4], workspace / release.PUBLISHER)
                    self.assertEqual(command[-2:], ["-ReserveUrl", "fixture"])

            with (patch.object(release.subprocess, "check_output",
                               side_effect=[env["GITHUB_SHA"], env["RELEASE_TAG_OBJECT"], env["RELEASE_COMMIT"]]) as git,
                  patch.object(release.subprocess, "run", side_effect=execute) as run):
                release.promote(env)
                self.assertEqual(git.call_args.args[0][-1], "refs/tags/v1.2.3^{commit}")
                self.assertEqual(run.call_count, 3)
                self.assertEqual(run.call_args.args[0][:4], ["git", "worktree", "remove", "--force"])

            with (patch.object(release.subprocess, "check_output", side_effect=[env["GITHUB_SHA"], "f" * 40]),
                  patch.object(release.subprocess, "run") as run):
                with self.assertRaisesRegex(ValueError, "tag differs"):
                    release.promote(env)
                run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
