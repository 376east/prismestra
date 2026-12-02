"""Packaging fixtures exercise archive, prerequisite and isolation boundaries."""

import hashlib
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import zipfile

import build_windows_candidate as candidate
import package_installer as installer
import windows_authenticode


def fingerprint(data):
    return hashlib.sha256(data).hexdigest()


def amd64_fixture(linker=(14, 51), subsystem=3):
    pe = bytearray(24 + 240)
    pe[:6] = b"PE\0\0\x64\x86"
    struct.pack_into("<H", pe, 20, 240)
    struct.pack_into("<HBB", pe, 24, 0x20B, *linker)
    struct.pack_into("<H", pe, 24 + 68, subsystem)
    return b"MZ" + bytes(58) + struct.pack("<I", 64) + pe


class InstallerPackaging(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.app = self.root / "app.exe"
        self.app.write_bytes(amd64_fixture())
        self.namespace = "bf65d1de-875d-40de-8dbc-f6799d222115"

    def component(self, extra=(), incorrect_pin=False, listed=(), linker=(14, 44)):
        source = self.root / "component.zip"
        name = "runtime/OpenRGB.exe"
        image = amd64_fixture(linker)
        pinned = fingerprint(b"wrong") if incorrect_pin else fingerprint(image)
        manifest = {
            "version": 1, "scope": "packaging_only", "engine_revision": "b" * 40,
            "engine_sha256": pinned,
            "files": [{"path": name, "sha256": pinned, "size": len(image)}],
        }
        for item in listed:
            manifest["files"].append({"path": item, "sha256": fingerprint(b"fixture"), "size": 7})
        with zipfile.ZipFile(source, "w") as archive:
            for item in listed:
                archive.writestr(item, b"fixture")
            archive.writestr(name, image)
            archive.writestr("component-manifest.json", json.dumps(manifest))
            for path in extra:
                archive.writestr(path, b"fixture")
        return source

    def test_nested_build_recipe_is_preserved_but_nested_runtime_is_rejected(self):
        recipe = "build/pawniolib/CMakeLists.txt"
        archive = self.component(listed=(recipe,))
        destination = self.root / "component"
        installer.extract_component(archive, destination, installer.sha256(archive))
        self.assertEqual((destination / recipe).read_bytes(), b"fixture")
        archive = self.component(listed=("runtime/unknown/child.dll",))
        with self.assertRaisesRegex(ValueError, "Unexpected component directory"):
            installer.extract_component(archive, self.root / "bad", installer.sha256(archive))

    def test_component_rejects_traversal_and_windows_reserved_names(self):
        for name in ("../escape.exe", "runtime/../escape.exe", "runtime/COM1.exe", "runtime/x.dll:stream"):
            with self.subTest(name=name):
                archive = self.component(extra=(name,))
                destination = self.root / "staged"
                with self.assertRaisesRegex(ValueError, "Unsafe archive path"):
                    installer.extract_component(archive, destination, installer.sha256(archive))
                self.assertFalse(destination.exists())
        self.assertFalse((self.root / "escape.exe").exists())

    def test_component_rejects_case_insensitive_duplicate(self):
        archive = self.component(extra=("runtime/openrgb.exe",))
        with self.assertRaisesRegex(ValueError, "repeated component"):
            installer.extract_component(archive, self.root / "stage", installer.sha256(archive))

    def test_component_rejects_unlisted_file(self):
        archive = self.component(extra=("runtime/unlisted.dll",))
        with self.assertRaisesRegex(ValueError, "differ from the manifest"):
            installer.extract_component(archive, self.root / "stage", installer.sha256(archive))

    def test_component_validates_inner_file_pins_even_with_valid_outer_pin(self):
        archive = self.component(incorrect_pin=True)
        with self.assertRaisesRegex(ValueError, "unpinned file: OpenRGB.exe"):
            installer.extract_component(archive, self.root / "stage", installer.sha256(archive))

    def prerequisite_lock(self):
        lock = json.loads((installer.ROOT / "installer/prerequisites.lock.json").read_text())
        lock["packages"].pop("pawnio")
        return lock

    def test_runtime_floor_rejects_malformed_and_newer_than_bundle(self):
        lock = self.prerequisite_lock()
        path = self.root / "prerequisites.json"
        installer.write_json(path, lock)
        _, floor = installer.read_prerequisite_lock(path)
        self.assertEqual(floor, (14, 51, 36247, 0))
        for value in (None, "14.51", "14.51.65536.0", "14.53.0.0"):
            with self.subTest(floor=value):
                lock["minimum_vc_runtime"] = value
                installer.write_json(path, lock)
                with self.assertRaisesRegex(ValueError, "minimum_vc_runtime"):
                    installer.read_prerequisite_lock(path)

    def test_linker_above_runtime_floor_is_rejected_before_copy(self):
        lock = self.root / "prerequisites.json"
        installer.write_json(lock, self.prerequisite_lock())
        _, floor = installer.read_prerequisite_lock(lock)
        archive = self.component(linker=(14, 52))
        backend = self.root / "staged-backend"
        with self.assertRaisesRegex(ValueError, r"OpenRGB.exe linker 14\.52"):
            installer.extract_component(archive, backend, installer.sha256(archive), floor)
        self.assertFalse(backend.exists())

        self.app.write_bytes(amd64_fixture((14, 52)))
        args = self.arguments(
            test_namespace=None, prerequisite_lock=lock, prerequisite_dir=self.root, release_dir=self.root,
        )
        with self.assertRaisesRegex(ValueError, r"Prismestra.exe linker 14\.52"):
            installer.package(args)
        self.assertFalse(args.output.exists())

    def test_prerequisite_rejects_bootstrapper_metadata_before_authenticode(self):
        lock = self.prerequisite_lock()
        lock["packages"]["vc_redist_x64"]["file"] = "download-vc.exe"
        path = self.root / "prerequisites.json"
        installer.write_json(path, lock)
        with patch.object(installer, "authenticode") as verify:
            with self.assertRaisesRegex(ValueError, "Invalid prerequisite pin"):
                packages, _ = installer.read_prerequisite_lock(path)
                installer.stage_prerequisites(packages, self.root, self.root / "staged")
        verify.assert_not_called()

    @unittest.skipUnless(os.name == "nt", "Requires Windows Authenticode")
    def test_hash_pinned_unsigned_prerequisite_is_rejected(self):
        lock = self.prerequisite_lock()
        item = lock["packages"]["vc_redist_x64"]
        payload = self.root / item["file"]
        with payload.open("wb") as stream:
            stream.write(amd64_fixture())
            stream.truncate(11 << 20)
        item["sha256"] = installer.sha256(payload)
        item["size"] = payload.stat().st_size
        path = self.root / "prerequisites.json"
        installer.write_json(path, lock)
        with patch.object(installer.subprocess, "run") as execute:
            with self.assertRaisesRegex(ValueError, "Authenticode validation failed"):
                packages, _ = installer.read_prerequisite_lock(path)
                installer.stage_prerequisites(packages, self.root, self.root / "staged")
        execute.assert_not_called()

    def test_authenticode_requires_exact_trusted_signer_name(self):
        with patch.object(windows_authenticode, "trusted_signer_name", return_value="Microsoft Corporation") as signer:
            installer.authenticode(self.app, "microsoft corporation")
            signer.assert_called_once_with(self.app)
        with patch.object(windows_authenticode, "trusted_signer_name", return_value="Other Microsoft Corporation"):
            with self.assertRaisesRegex(ValueError, "Unexpected prerequisite publisher"):
                installer.authenticode(self.app, "Microsoft Corporation")

    def test_inno_bootstrap_is_launched_directly_in_portable_mode(self):
        root = self.root / "bootstrap with spaces"
        root.mkdir()
        bootstrap = root / "inno installer.exe"
        bootstrap.touch()
        expected = root / "inno" / "ISCC.exe"

        with patch.object(candidate, "run") as launch:
            with self.assertRaisesRegex(ValueError, "did not produce"):
                candidate.install_inno(root, bootstrap)
            launch.assert_called_once_with(
                bootstrap.resolve(), "/PORTABLE=1", "/SP-", "/VERYSILENT",
                "/SUPPRESSMSGBOXES", "/NORESTART", "/NOICONS",
                f"/DIR={expected.parent.resolve()}", cwd=root.resolve(),
            )
            expected.parent.mkdir()
            expected.touch()
            self.assertEqual(candidate.install_inno(root, bootstrap), expected.resolve())

    def arguments(self, **overrides):
        component = self.component()
        defaults = dict(
            version="0.1.0.5", expected_commit="a" * 40,
            app_exe=self.app, app_sha256=installer.sha256(self.app),
            component_zip=component, component_sha256=installer.sha256(component),
            output=self.root / "first", test_namespace=self.namespace,
            prerequisite_lock=None, prerequisite_dir=None, release_dir=None,
            stage_only=True, iscc=None,
        )
        defaults["lightweight"] = False
        return SimpleNamespace(**(defaults | overrides))

    def test_namespace_and_version_reject_traversal_and_non_numeric_versions(self):
        with self.assertRaisesRegex(ValueError, "lowercase GUID"):
            installer.package(self.arguments(test_namespace="../profile"))
        with self.assertRaisesRegex(ValueError, "differ from the production"):
            installer.package(self.arguments(test_namespace=installer.APP_ID))
        with self.assertRaisesRegex(ValueError, "numeric installer version"):
            installer.package(self.arguments(version="0.1.0-rc.1"))
        with self.assertRaisesRegex(ValueError, "cannot contain prerequisites"):
            installer.package(self.arguments(prerequisite_lock=self.root / "fake.lock"))

    @unittest.skipUnless(
        os.name == "nt" and os.environ.get("PRISMESTRA_TEST_LEGACY_POWERSHELL") == "1",
        "Opt-in test for the legacy PowerShell lifecycle harness",
    )
    def test_generated_standard_user_worker_has_unicode_bom_and_parses_in_powershell_5(self):
        script = r'''
$ErrorActionPreference = 'Stop'
$tokens = $null; $errors = $null
$text = [IO.File]::ReadAllText($env:PRISMESTRA_WORKER_SOURCE, [Text.UTF8Encoding]::new($false, $true))
$ast = [Management.Automation.Language.Parser]::ParseInput($text, [ref]$tokens, [ref]$errors)
if ($errors) { throw ($errors | Out-String) }
$assignment = $ast.Find({param($a) $a -is [Management.Automation.Language.AssignmentStatementAst] -and $a.Left.Extent.Text -ceq '$worker'}, $true)
$literal = $assignment.Find({param($a) $a -is [Management.Automation.Language.StringConstantExpressionAst] -and $a.StringConstantType.ToString() -ceq 'SingleQuotedHereString'}, $true)
$writer = $ast.Find({param($a) $a -is [Management.Automation.Language.InvokeMemberExpressionAst] -and $a.Member.Value -ceq 'WriteAllText' -and $a.Arguments[0].Extent.Text -ceq '$workerFile'}, $true)
if (-not $literal -or -not $writer) { throw 'Generated worker source or writer missing' }
$worker = $literal.Value
$workerFile = $env:PRISMESTRA_WORKER_FIXTURE
# Execute only the real file-generation expression, never the test's account/installer actions.
& ([scriptblock]::Create($writer.Extent.Text))
$bytes = [IO.File]::ReadAllBytes($workerFile)
if ($bytes.Length -lt 3 -or $bytes[0] -ne 239 -or $bytes[1] -ne 187 -or $bytes[2] -ne 191) {
    throw 'Windows PowerShell worker lacks its UTF-8 BOM'
}
[void][Management.Automation.Language.Parser]::ParseFile($workerFile, [ref]$tokens, [ref]$errors)
if ($errors) { throw ($errors | Out-String) }
$assignment = $ast.Find({param($a) $a -is [Management.Automation.Language.AssignmentStatementAst] -and $a.Left.Extent.Text -ceq '$wrapper'}, $true)
$literal = $assignment.Find({param($a) $a -is [Management.Automation.Language.StringConstantExpressionAst] -and $a.StringConstantType.ToString() -ceq 'SingleQuotedHereString'}, $true)
$wrapper = $literal.Value
$wrapperFile = Join-Path (Split-Path $workerFile) 'invoke-worker.ps1'
$writer = $ast.Find({param($a) $a -is [Management.Automation.Language.InvokeMemberExpressionAst] -and $a.Member.Value -ceq 'WriteAllText' -and $a.Arguments[0].Extent.Text -ceq '$wrapperFile'}, $true)
& ([scriptblock]::Create($writer.Extent.Text))
[void][Management.Automation.Language.Parser]::ParseFile($wrapperFile, [ref]$tokens, [ref]$errors)
if ($errors) { throw ($errors | Out-String) }
$id = '01234567-89ab-cdef-0123-456789abcdef'
$install = 'C:\Program Files\Prismestra Lifecycle Test\' + $id
$sid = 'S-1-5-21-1234567890-1234567890-1234567890-1001'
$powershell = Join-Path $PSHOME 'powershell.exe'
$arguments = $ast.Find({param($a) $a -is [Management.Automation.Language.AssignmentStatementAst] -and $a.Left.Extent.Text -ceq '$workerArguments'}, $true)
$workerArguments = & ([scriptblock]::Create($arguments.Right.Extent.Text))
if (($powershell.Length + $workerArguments.Length + 4) -ge 1024) { throw 'Fixture exceeds CreateProcessWithLogonW command-line limit' }
# Exercise the real wrapper with harmless scripts, never the account/installer worker.
[IO.File]::WriteAllText($workerFile, 'Write-Output "fixture success"; exit 0', [Text.UTF8Encoding]::new($true))
& $powershell -NoProfile -NonInteractive -File $wrapperFile $install $id $sid
if ($LASTEXITCODE -ne 0) { throw 'Wrapper failed to return successful status' }
$log = Join-Path (Split-Path $workerFile) 'worker-output.log'
if ([IO.File]::ReadAllText($log) -notmatch 'fixture success') { throw 'Wrapper lost output' }
[IO.File]::WriteAllText($workerFile, 'throw "fixture failure"', [Text.UTF8Encoding]::new($true))
& $powershell -NoProfile -NonInteractive -File $wrapperFile $install $id $sid
if ($LASTEXITCODE -ne 1 -or [IO.File]::ReadAllText($log) -notmatch 'fixture failure') { throw 'Wrapper lost failure status or diagnostic' }
exit 0
'''
        import base64
        powershell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        result = subprocess.run(
            [str(powershell), "-NoProfile", "-NonInteractive", "-EncodedCommand",
             base64.b64encode(script.encode("utf-16-le")).decode()],
            env=os.environ | {
                "PRISMESTRA_WORKER_SOURCE": str(installer.ROOT / "installer/test_standard_user.ps1"),
                "PRISMESTRA_WORKER_FIXTURE": str(self.root / "worker.ps1"),
            }, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_isolated_stage_is_deterministic_and_upgrade_preserves_namespace(self):
        first = self.arguments()
        same = SimpleNamespace(**(vars(first) | {"output": self.root / "same"}))
        upgrade = SimpleNamespace(**(vars(first) | {
            "version": "0.1.0.6", "output": self.root / "upgrade",
        }))
        self.assertEqual(installer.package(first), installer.package(same))
        installer.package(upgrade)
        manifests = [
            json.loads((args.output / "stage/payload/install-manifest.json").read_bytes())
            for args in (first, upgrade)
        ]
        self.assertEqual([m["installer_version"] for m in manifests], ["0.1.0.5", "0.1.0.6"])
        self.assertTrue(all(m["data_namespace"] == self.namespace and not m["prerequisites"] for m in manifests))
        self.assertTrue(all(m["backend"]["relative_executable"].endswith("/runtime/OpenRGB.exe") for m in manifests))

    def test_setup_stages_only_native_companions_with_expected_imports(self):
        policy = amd64_fixture(subsystem=2) + b"policy"
        legacy = amd64_fixture(subsystem=2) + b"legacy"

        def fake_build(command, **_kwargs):
            output = Path(command[command.index("--target-dir") + 1]) / "x86_64-pc-windows-msvc/release"
            output.mkdir(parents=True)
            (output / "prismestra-setup-policy.exe").write_bytes(policy)
            (output / "prismestra-legacy-startup.exe").write_bytes(legacy)

        with patch.object(installer.subprocess, "run", side_effect=fake_build) as build, patch.object(
            installer, "pe_imports", side_effect=[
                {"normal": ["kernel32.dll"], "delay": []},
                {"normal": ["kernel32.dll", "user32.dll"], "delay": []},
            ]
        ):
            hashes = installer.stage_setup_tools(self.root)
        self.assertIn("--bins", build.call_args.args[0])
        self.assertEqual(build.call_args.kwargs["env"]["CARGO_ENCODED_RUSTFLAGS"], "-C\x1ftarget-feature=+crt-static")
        self.assertEqual(hashes, {
            installer.POLICY_TOOL: fingerprint(policy),
            installer.LEGACY_STARTUP_TOOL: fingerprint(legacy),
        })

    def test_light_and_offline_share_one_native_build_and_retain_separate_pins(self):
        lock = self.root / "prerequisites.json"
        installer.write_json(lock, self.prerequisite_lock())
        args = self.arguments(
            test_namespace=None, prerequisite_lock=lock, prerequisite_dir=self.root, release_dir=self.root,
            lightweight=True,
        )
        offline = self.root / "offline"
        tools = {
            installer.POLICY_TOOL: b"fixture policy",
            installer.LEGACY_STARTUP_TOOL: b"fixture legacy helper",
        }
        probe = b"fixture probe"

        def build_tools(path):
            for name, data in tools.items():
                (path / name).write_bytes(data)
            return {name: fingerprint(data) for name, data in tools.items()}

        def build_probe(path):
            (path / installer.WEBVIEW_PROBE).write_bytes(probe)
            return fingerprint(probe)

        with (
            patch.object(installer, "stage_app_notices", return_value="Sources.zip"),
            patch.object(installer, "stage_prerequisites", side_effect=lambda pins, source, path: path.mkdir()),
            patch.object(installer, "stage_webview_probe", side_effect=build_probe) as probe_build,
            patch.object(installer, "stage_setup_tools", side_effect=build_tools) as tool_build,
        ):
            receipts = installer.package_both(args, offline)
        probe_build.assert_called_once()
        tool_build.assert_called_once()
        for variant, output, webview in (
            ("light", args.output, "webview2_bootstrapper"),
            ("offline", offline, "webview2_x64"),
        ):
            stage = output / "stage"
            manifest = stage / "payload/install-manifest.json"
            prerequisites = json.loads(manifest.read_bytes())["prerequisites"]
            self.assertEqual(prerequisites.keys(), {"vc_redist_x64", webview})
            self.assertEqual(receipts[variant]["manifest_sha256"], installer.sha256(manifest))
            self.assertEqual(receipts[variant]["webview_probe_sha256"], fingerprint(probe))
            self.assertEqual((stage / "prerequisites" / installer.WEBVIEW_PROBE).read_bytes(), probe)
            target = json.loads((stage / "prerequisites" / installer.UPDATE_TARGET).read_bytes())
            self.assertEqual(target["policy_tool_sha256"], fingerprint(tools[installer.POLICY_TOOL]))
            self.assertEqual(target["legacy_startup_sha256"], fingerprint(tools[installer.LEGACY_STARTUP_TOOL]))
            for name, data in tools.items():
                self.assertEqual((stage / "payload" / name).read_bytes(), data)
        self.assertNotEqual(receipts["light"]["manifest_sha256"], receipts["offline"]["manifest_sha256"])

    def test_production_setup_pins_the_files_required_to_finalize_an_upgrade(self):
        lock = self.root / "prerequisites.json"
        installer.write_json(lock, self.prerequisite_lock())
        args = self.arguments(
            test_namespace=None, prerequisite_lock=lock, prerequisite_dir=self.root, release_dir=self.root,
        )
        tool_bytes = {
            installer.POLICY_TOOL: b"fixture policy tool",
            installer.LEGACY_STARTUP_TOOL: b"fixture legacy helper",
        }

        def setup_tools(payload):
            for name, data in tool_bytes.items():
                (payload / name).write_bytes(data)
            return {name: fingerprint(data) for name, data in tool_bytes.items()}

        with (
            patch.object(installer, "stage_app_notices", return_value="Sources.zip"),
            patch.object(installer, "stage_prerequisites", side_effect=lambda pins, source, path: path.mkdir()),
            patch.object(installer, "stage_webview_probe", return_value="0" * 64),
            patch.object(installer, "stage_setup_tools", side_effect=setup_tools),
        ):
            installer.package(args)
        stage = args.output / "stage"
        payload = stage / "payload"
        target = stage / "prerequisites" / installer.UPDATE_TARGET
        pins = json.loads(target.read_bytes())
        component = payload / "components/openrgb"
        self.assertEqual(pins, {
            "app_sha256": installer.sha256(payload / "Prismestra.exe"),
            "policy_tool_sha256": installer.sha256(payload / installer.POLICY_TOOL),
            "legacy_startup_sha256": installer.sha256(payload / installer.LEGACY_STARTUP_TOOL),
            "install_manifest_sha256": installer.sha256(payload / "install-manifest.json"),
            "component_manifest_sha256": installer.sha256(component / "component-manifest.json"),
            "runtime_sha256": {"OpenRGB.exe": installer.sha256(component / "runtime/OpenRGB.exe")},
        })
        self.assertIn(f'#define UpdateTargetSha256 "{installer.sha256(target)}"',
                      (stage / "generated.iss").read_text())

    def test_native_setup_companions_cannot_use_the_console_subsystem(self):
        with self.assertRaisesRegex(ValueError, "Windows GUI executable"):
            installer.check_amd64_executable(io.BytesIO(amd64_fixture()), "helper.exe", require_gui=True)

    def test_setup_and_uninstall_have_no_shell_entry_and_keep_legacy_order(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        guard = (installer.ROOT / "installer/guard-native.iss").read_text(encoding="utf-8")
        for shell in ("powershell.exe", "pwsh.exe", "cmd.exe", "sh.exe", ".ps1"):
            self.assertNotIn(shell, (source + guard).lower())
        retirement = source.split("procedure RetireLegacyStartup(", 1)[1].split("procedure ApplyStartupPreference(", 1)[0]
        self.assertLess(retirement.index("LegacyStartup('Prepare'"), retirement.index("--setup-prepare-installed"))
        self.assertLess(retirement.index("--setup-prepare-installed"), retirement.index("LegacyStartup('Disable'"))
        self.assertIn("RunManagedPolicy('--uninstall'", source)

    def test_new_startup_policy_targets_the_original_account_and_precedes_legacy_removal(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        apply = source.split("procedure ApplyStartupPreference(", 1)[1].split("#endif", 1)[0]
        retire_run = "RunOriginalSetupProbe('--retire-startup "
        self.assertLess(apply.index("if Preference = 'preserve' then Exit;"), apply.index("if SID = ''"))
        self.assertLess(apply.index("if SID = ''"), apply.index("RunInstalledPolicy(Operation"))
        self.assertIn("SetupOriginalSID := OriginalStartupSID;\n    ApplyStartupPreference(SetupOriginalSID);", source)
        self.assertLess(apply.index("RunInstalledPolicy(Operation"), apply.index(retire_run))
        self.assertLess(apply.index(retire_run), apply.index("RetireLegacyStartup(SID)"))
        self.assertNotIn("CurrentSID", apply)
        uninstall = source.split("procedure CurUninstallStepChanged(", 1)[1]
        self.assertLess(uninstall.index("RunManagedPolicy('--verify-uninstall'"), uninstall.index("GuardInstall('Stop')"))
        self.assertLess(uninstall.index("GuardInstall('Stop')"), uninstall.index("--startup-remove-all"))
        self.assertLess(uninstall.index("--startup-remove-all"), uninstall.rindex("GuardInstall('Stop')"))
        self.assertLess(uninstall.index("--startup-remove-all"), uninstall.index("RunManagedPolicy('--uninstall'"))

    def test_startup_changes_on_update_require_a_current_choice(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        tasks = source.split("[Tasks]", 1)[1].split("[Files]", 1)[0]
        for name in ("autostart", "disableautostart"):
            upgrade = [line for line in tasks.splitlines() if f'Name: "{name}";' in line and "Check: IsStartupUpdate" in line]
            self.assertEqual(len(upgrade), 1)
            self.assertIn("Flags: unchecked checkedonce;", upgrade[0])
        self.assertRegex(tasks, r'Name: "autostart";[^\n]+Flags: unchecked; Check: IsFreshStartupInstall')
        prepare = source.split("function PrepareToInstall(", 1)[1]
        conflict = "WizardIsTaskSelected('autostart') and WizardIsTaskSelected('disableautostart')"
        self.assertLess(prepare.index(conflict), prepare.index("GuardInstall('Check')"))

    def test_desktop_shortcut_is_optional_and_starts_the_installed_session(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        tasks = source.split("[Tasks]", 1)[1].split("[Files]", 1)[0]
        self.assertRegex(tasks, r'Name: "desktopicon";[^\n]*Flags: unchecked')
        icons = source.split("[Icons]", 1)[1].split("[UninstallDelete]", 1)[0]
        self.assertRegex(icons, r'Name: "\{autoprograms\}[^\n]*Parameters: "--installed"')
        self.assertRegex(icons, r'Name: "\{autodesktop\}[^\n]*Parameters: "--installed";[^\n]*Tasks: desktopicon')

    def test_setup_uses_the_standard_finish_checkbox_without_elevated_launch(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        run = source.split("[Run]", 1)[1].split("[UninstallDelete]", 1)[0]
        self.assertIn('Parameters: "--setup-launch-installed"', run)
        self.assertIn("Flags: postinstall runasoriginaluser skipifsilent", run)
        self.assertNotIn("unchecked", run)
        self.assertIn("Check: OfferLaunch", run)
        self.assertNotIn("function ShouldSkipPage(", source)
        offer = source.split("function OfferLaunch:", 1)[1].split("procedure CurPageChanged(", 1)[0]
        self.assertIn("UpdateFinalized and not RebootRequired", offer)
        self.assertIn("(SetupOriginalSID <> '') and GuardInstall('Check')", offer)
        page = source.split("procedure CurPageChanged(", 1)[1].split("#endif", 1)[0]
        self.assertIn("Open it from the Start menu", page)
        self.assertIn("double-click Setup from your usual Windows account", page)

    def test_setup_notifies_only_interactive_verified_legacy_deferrals(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        legacy = source.split("function LegacyStartup(", 1)[1].split("#endif", 1)[0]
        self.assertIn("if Action = 'Disable' then Args := Args + ' --setup-outcome';", legacy)
        self.assertIn("GetSHA256OfFile(Tool) = '{#LegacyStartupToolSha256}'", legacy)
        self.assertRegex(
            legacy,
            r"Code := LegacyStartup\('Disable', SID\);\s*(?:\{[^}]*\}\s*)?"
            r"LegacyStartupPermissionsDeferred := \(Code = 20\) or \(Code = 21\);"
            r"\s*if LegacyStartupPermissionsDeferred then\s*Log\(",
        )
        self.assertEqual(source.count("RetireLegacyStartup"), 2)
        self.assertEqual(source.count("SuppressibleMsgBox("), 1)
        finish = source.split("if (Step = ssDone)", 1)[1].split("procedure RemoveLoadedRunEntries;", 1)[0]
        self.assertRegex(
            finish,
            r"if \(Step = ssDone\) and not WizardSilent and LegacyStartupPermissionsDeferred then"
            r"\s*SuppressibleMsgBox\(",
        )
        self.assertIn("old Prismestra sign-in tasks", finish)
        self.assertIn("entries whose actions reference the folder", finish)
        self.assertIn("See the Setup log", finish)
        self.assertNotRegex(finish, r"(?m)^\s*#[0-9]")

    def test_setup_resolves_required_runtimes_before_stopping_the_resident(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        prepare = source.split("function PrepareToInstall(", 1)[1].split("function UnfinishedUpdateMessage", 1)[0]
        self.assertEqual(prepare.count("GuardInstall('Stop')"), 1)
        steps = (
            "RunSetupUpgrade('--inspect-upgrade'",
            "if ManagedUpdate and",
            "if not WebViewReady then",
            "if not VcRuntimeReady then",
            "GuardInstall('Stop')",
            "InstallPrerequisite('PawnIO_setup.exe'",
            "GuardInstall('Prepare')",
            "RunSetupUpgrade('--begin-upgrade'",
        )
        positions = [prepare.index(step) for step in steps]
        self.assertEqual(positions, sorted(positions))
        webview = prepare[positions[2]:positions[3]]
        self.assertIn("if Result <> '' then begin", webview)
        self.assertIn("Exit;", webview)
        self.assertIn("if Result <> '' then Exit;", prepare[positions[3]:positions[4]])

    def test_unfinished_update_takes_priority_over_a_prerequisite_restart(self):
        source = (installer.ROOT / "installer/Prismestra.iss").read_text(encoding="utf-8")
        self.assertNotIn("function NeedRestart:", source)
        exit_handler = source.split("function GetCustomSetupExitCode:", 1)[1].split("procedure CurPageChanged", 1)[0]
        self.assertRegex(exit_handler, r"if not UpdateFinalized then Result := 9\s+else if RebootRequired")

    @unittest.skipUnless(os.name == "nt", "Requires the x64 Windows Rust toolchain")
    def test_builds_webview_probe_without_a_redistributable_and_checks_versions(self):
        probe_hash = installer.stage_webview_probe(self.root)
        self.assertEqual(probe_hash, installer.sha256(self.root / installer.WEBVIEW_PROBE))
        test_image = self.root / "probe-tests.exe"
        subprocess.run([
            "rustc", "--edition", "2024", "--target", "x86_64-pc-windows-msvc",
            "-C", "target-feature=+crt-static", "--test", "--crate-name", "prismestra_setup_probe_tests",
            "-o", str(test_image), str(installer.ROOT / "installer/webview-probe.rs"),
        ], check=True)
        subprocess.run([str(test_image)], check=True)


if __name__ == "__main__":
    unittest.main()
