"""Exercise Windows check selection with raw records and a real merge checkout."""

from contextlib import redirect_stderr, redirect_stdout
import io
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import select_windows_checks as selector
from select_windows_checks import Scope


SCRIPT = Path(selector.__file__).resolve()


def raw_change(path, old_mode="100644", new_mode="100644", status="M"):
    old_id = "0000000" if old_mode == "000000" else "1234567"
    new_id = "0000000" if new_mode == "000000" else "7654321"
    if isinstance(path, str):
        path = path.encode()
    return f":{old_mode} {new_mode} {old_id} {new_id} {status}\0".encode() + path + b"\0"


class SelectionTest(unittest.TestCase):
    def test_release_request_selects_one_exact_bounded_version(self):
        self.assertIsNone(selector.release_version(b"Reviewed-by: example\n"))
        self.assertEqual(selector.release_version(b"Other: 1\r\nPrismestra-Setup-Candidate: 0.2.5.0\r\n"),
                         "0.2.5.0")
        for invalid in (
            b"Prismestra-Setup-Candidate: 0.2.5.1",
            b"Prismestra-Setup-Candidate: 00.2.5.0",
            b"Prismestra-Setup-Candidate: 0.2.65536.0",
            b"prismestra-setup-candidate: 0.2.5.0",
            b"Prismestra-Setup-Candidate: 0.2.5.0\nPrismestra-Setup-Candidate: 0.2.6.0",
        ):
            with self.subTest(trailer=invalid), self.assertRaises(ValueError):
                selector.release_version(invalid)

    def test_scope_table(self):
        cases = {
            Scope.QUICK: (
                "README.ru.md",
                "docs/guides/a new guide.md",
                "docs/portable-launch.md",
                "docs/managed-openrgb.md",
                "docs/validation/windows-full-kit-20261109.json",
                "docs/validation/windows-full-kit-20261110.json",
                "docs/assets/prismestra-nameplate.png",
                "docs/devices/openrgb.json",
                "docs/devices/lookup.test.mjs",
                "docs/site/setup-download.mjs",
                "docs/site/shots/flipbook/poster.webp",
                ".github/ISSUE_TEMPLATE/bug.yml",
                ".github/ISSUE_TEMPLATE/config.yml",
                ".github/ISSUE_TEMPLATE/device.yml",
                ".github/ISSUE_TEMPLATE/proposal.yml",
                ".github/actions/stage-device-lookup/action.yml",
                ".github/workflows/device-lookup.yml",
                "scripts/build_device_model_catalog.py",
                "scripts/test_build_device_model_catalog.py",
                "src/lighting/fixtures/README.md",
                "src/lcd/fixtures/fancontrol-wire-provenance.md",
                "src/sensors/fixtures/nvapi-thermal-provenance.md",
                "src/transport/fixtures/pawnio-native-provenance.md",
                "vendor/openrgb2/LOCAL-CHANGES.md",
            ),
            Scope.SOFTWARE: (
                "tests/openrgb_pipeline.rs",
                "tests/support/openrgb_peer.rs",
                "tests/fixtures/device-candidates.json",
                "tests/native_ui_ipc.cjs",
                "examples/runtime_stand.rs",
                "scripts/test_shell_acceptance.py",
                "scripts/test_portable_launcher.py",
            ),
            Scope.APP: (
                "src/bin/pc-control-ui.rs",
                "src/app/first_run/startup.rs",
                "src/lighting/color.rs",
                "src/runtime/scene/procedural/simulations.rs",
                "src/ui/windows/first_run.rs",
                "src/ui/windows/web/index.html",
                "src/ui/windows/web/scene-file.css",
                "src/ui/windows/web/app.js",
                "src/ui/windows/web/assets/favicon.svg",
            ),
            Scope.PACKAGE: (
                "docs/openrgb-component-verification.md",
                "docs/OpenRGB-Component-Verification.md",
                "docs/metadata/schema.md",
                "docs/tools/command.py",
                "docs/validation/tool.py",
                "docs/validation/subdir/evidence.json",
                "docs/validation/metadata.json",
                "docs/site/new-binary.exe",
                "docs/site/subdir/.gitattributes",
                "docs/devices/.gitmodules",
                "docs/vendor/THIRD-PARTY-NOTICES.md",
                "docs/devices/res/Nul.md",
                "docs/aux/guide.md",
                "docs/trailing-space /guide.md",
                "docs/site/dir\\guide.md",
                "docs/new\nline.md",
                b"docs/non-UTF-8-\xff.md",
                "docs/resources/help.md",
                "README.txt",
                "LICENSE",
                ".gitmodules",
                ".gitattributes",
                "Cargo.lock",
                "build.rs",
                ".github/ISSUE_TEMPLATE/new.yml",
                ".github/ISSUE_TEMPLATE/proposal.yaml",
                ".github/workflows/stable-release.yml",
                "examples/setup_upgrade_routes.rs",
                "tests/new_fixture.rs",
                "examples/new_probe.rs",
                "scripts/test_new_script.py",
                "scripts/test_package_installer.py",
                "scripts/test_package_release.py",
                "scripts/component_archive.py",
                "scripts/installer/verify_promotion_candidate.ps1",
                "scripts/portable/Start saved scene.cmd",
                "components/openrgb/source-lock.json",
                "resources/lcd/README.md",
                "src/bin/prismestra-legacy-startup/main.rs",
                "src/lighting/Test-LICENSEMIT.rs",
                "src/lighting/fixtures/math-fixtures.bin",
                "src/lighting/fixtures/LICENSEMIT.md",
                "src/capture/fixtures/new.md",
                "src/runtime/resources/model.rs",
                "src/ui/windows/web/assets/SourceSans3-OFL.txt",
                "src/ui/windows/web/assets/SourceSans3.ttf",
                "src/ui/windows/web/copyright.js",
                "src/ui/windows/web/.gitattributes",
                "third-party-notices/README.md",
                "vendor/openrgb2/src/lib.rs",
                "unknown/feature.toml",
            ),
        }
        for expected, paths in cases.items():
            for path in paths:
                with self.subTest(path=path):
                    self.assertEqual(selector.select_checks(raw_change(path)), (expected, False))

    def test_modes_and_added_editor_assets(self):
        cases = (
            ("docs/new guide.md", "000000", "100644", "A", Scope.QUICK),
            ("docs/old guide.md", "100644", "000000", "D", Scope.QUICK),
            ("docs/site/shots/desk-1.webp", "100644", "000000", "D", Scope.QUICK),
            ("docs/validation/receipt.json", "100644", "120000", "T", Scope.PACKAGE),
            (".github/ISSUE_TEMPLATE/proposal.yml", "100644", "120000", "T", Scope.PACKAGE),
            ("docs/executable.md", "100755", "100755", "M", Scope.PACKAGE),
            ("docs/executable.md", "100644", "100755", "M", Scope.PACKAGE),
            ("docs/executable.md", "000000", "100755", "A", Scope.PACKAGE),
            ("docs/guide.md", "100644", "120000", "T", Scope.PACKAGE),
            ("docs/guide.md", "120000", "000000", "D", Scope.PACKAGE),
            ("docs/devices/guide.md", "160000", "160000", "M", Scope.PACKAGE),
            ("src/lighting/color.rs", "000000", "100644", "A", Scope.APP),
            ("src/ui/windows/web/app.js", "100644", "000000", "D", Scope.APP),
            ("src/ui/windows/web/new.js", "000000", "100644", "A", Scope.PACKAGE),
        )
        for path, old_mode, new_mode, status, expected in cases:
            with self.subTest(path=path, old_mode=old_mode, new_mode=new_mode):
                raw = raw_change(path, old_mode, new_mode, status)
                self.assertEqual(selector.select_checks(raw), (expected, False))

    def test_mixed_scope_and_inno_precedence(self):
        docs = raw_change("README.md")
        software = raw_change("tests/devices.rs")
        app = raw_change("src/runtime/output.rs")
        unknown = raw_change("future-file")
        inno = raw_change("scripts/installer/Prismestra.iss", new_mode="000000", status="D")

        self.assertEqual(selector.select_checks(b""), (Scope.QUICK, False))
        self.assertEqual(selector.select_checks(docs + software), (Scope.SOFTWARE, False))
        self.assertEqual(selector.select_checks(software + docs + app), (Scope.APP, False))
        self.assertEqual(selector.select_checks(unknown + app + software), (Scope.PACKAGE, False))
        self.assertEqual(selector.select_checks(unknown + app + inno), (Scope.PACKAGE, True))
        self.assertEqual(selector.select_checks(inno + app + unknown), (Scope.PACKAGE, True))

    def test_inno_inputs(self):
        for path in (
            ".github/workflows/windows.yml",
            "scripts/build_windows_candidate.py",
            "scripts/check_inno_source.py",
            "scripts/installer/Guard.ISS",
            "scripts/installer/prerequisites.lock.json",
            "scripts/package_installer.py",
            "scripts/pinned_setup_download.py",
        ):
            with self.subTest(path=path):
                self.assertEqual(selector.select_checks(raw_change(path)), (Scope.PACKAGE, True))

    def test_only_known_inno_edits_use_light_setup(self):
        setup = raw_change("scripts/installer/Prismestra.iss")
        guard = raw_change("scripts/installer/guard-native.iss")
        self.assertEqual(selector.select_checks(setup + guard), (Scope.SETUP_LIGHT, True))
        for path in ("scripts/installer/prerequisites.lock.json", "scripts/package_installer.py", "Cargo.lock"):
            self.assertEqual(selector.select_checks(setup + raw_change(path)), (Scope.PACKAGE, True))

    def test_bad_raw_diff_fails_even_after_package_path(self):
        valid = raw_change("Cargo.toml")
        for malformed in (
            b"plain filename\0",
            valid[:-1],
            raw_change(""),
            raw_change("docs/page.md", status="R100"),
            raw_change("docs/page.md", old_mode="777777"),
            raw_change("docs/page.md", old_mode="000000"),
            raw_change("docs/page.md").replace(b"1234567", b"0000000"),
        ):
            with self.subTest(malformed=malformed):
                with self.assertRaises(ValueError):
                    selector.select_checks(valid + malformed)

    def test_cli_errors_without_emitting_outputs(self):
        for outcome in (
            FileNotFoundError("git"),
            subprocess.CalledProcessError(128, selector.DIFF_COMMAND),
            subprocess.CompletedProcess(selector.DIFF_COMMAND, 0, b"broken"),
        ):
            with self.subTest(outcome=outcome):
                stdout = io.StringIO()
                stderr = io.StringIO()
                with patch.object(sys, "argv", [str(SCRIPT)]), patch.object(subprocess, "run") as git:
                    if isinstance(outcome, Exception):
                        git.side_effect = outcome
                    else:
                        git.return_value = outcome
                    with redirect_stdout(stdout), redirect_stderr(stderr):
                        self.assertEqual(selector.main(), 1)
                    git.assert_called_once_with(
                        ("git", "diff", "--raw", "-z", "--no-renames", "HEAD^1", "HEAD", "--"),
                        check=True,
                        stdout=subprocess.PIPE,
                    )
                self.assertEqual(stdout.getvalue(), "")
                self.assertIn("Could not determine the PR check scope", stderr.getvalue())


class GitMergeTest(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q", "-b", "base")
        self.git("config", "user.email", "ci@example.invalid")
        self.git("config", "user.name", "CI")
        self.git("config", "commit.gpgsign", "false")

    def git(self, *args, input=None):
        return subprocess.run(
            ("git", *args), cwd=self.root, input=input, capture_output=True, check=True
        ).stdout.strip()

    def write(self, path, content):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")

    def commit(self, message):
        self.git("add", "--all")
        self.git("commit", "-qm", message)

    def cli(self):
        return subprocess.run(
            (sys.executable, str(SCRIPT)), cwd=self.root, text=True, capture_output=True
        )

    def assert_selection(self, scope, inno):
        result = self.cli()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, f"scope={scope}\ninno={inno}\n")

    def test_compares_actual_merge_to_first_parent(self):
        self.write("README.md", "base\n")
        self.commit("initial")
        self.git("checkout", "-qb", "topic")
        self.write("docs/guide 案.md", "topic\n")
        self.write("src/runtime/output.rs", "fn demo() {}\n")
        self.commit("topic changes")
        self.git("checkout", "-q", "base")
        self.write("Cargo.toml", "base advanced\n")
        self.commit("base-only package input")
        self.git("merge", "--no-ff", "-qm", "merged topic", "topic")

        self.assert_selection("app", "false")

    def test_renames_deletions_and_unsafe_git_modes(self):
        self.write("scripts/installer/Prismestra.iss", "test\n")
        self.write("scripts/installer/guard-native.iss", "guard\n")
        self.write("docs/old.md", "ordinary\n")
        self.write("docs/guide.md", "text\n")
        self.commit("initial")

        self.git("mv", "docs/old.md", "docs/new.md")
        self.commit("rename an ordinary doc")
        self.assert_selection("quick", "false")

        self.git("mv", "scripts/installer/Prismestra.iss", "docs/renamed.md")
        self.git("rm", "scripts/installer/guard-native.iss")
        self.commit("rename and delete Inno sources")
        self.assert_selection("package", "true")

        self.git("update-index", "--chmod=+x", "docs/guide.md")
        self.git("commit", "-qm", "change doc mode")
        self.assert_selection("package", "false")

        # Set index modes directly so these checks do not need Windows symlink support.
        blob = self.git("hash-object", "-w", "--stdin", input=b"guide.md").decode()
        self.git("update-index", "--add", "--cacheinfo", f"120000,{blob},docs/link.md")
        self.git("commit", "-qm", "add a symlink")
        self.assert_selection("package", "false")

        commit = self.git("rev-parse", "HEAD").decode()
        self.git("update-index", "--add", "--cacheinfo", f"160000,{commit},docs/submodule.md")
        self.git("commit", "-qm", "add a gitlink")
        self.assert_selection("package", "false")

    def test_missing_first_parent_fails(self):
        self.write("README.md", "first commit\n")
        self.commit("initial")

        result = self.cli()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")
        self.assertIn("Could not determine the PR check scope", result.stderr)


if __name__ == "__main__":
    unittest.main()
