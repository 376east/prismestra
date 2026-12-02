"""Use synthetic ZIPs and tools to check the cache without running a build."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import DEFAULT, call, patch
from zipfile import ZipFile

import build_openrgb_component as builder
import build_windows_candidate as candidate
import openrgb_cache as cache
from components import verify_openrgb_component as verifier
from components import build_hidapi, build_openrgb
from test_package_installer import amd64_fixture


class OpenRGBCacheTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.repo = self.root / "repo"
        self.component = self.repo / "components/openrgb"
        self.cache = self.root / "cache"
        self.source = "https://example.com/openrgb"
        self.revision = "a" * 40
        self.key = cache.KEY_PREFIX + "0" * 64

    def write(self, name, data):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return data

    def git(self, repo, *args):
        return builder.git_output(repo, *args)

    def commit(self, repo):
        self.git(repo, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "-c", "commit.gpgsign=false", "commit", "-qm", "Fixture")

    def pin_submodule(self, revision):
        self.git(self.repo, "update-index", "--add", "--cacheinfo",
                 f"160000,{revision},{builder.OPENRGB_UPSTREAM}")
        self.git(self.repo, "add", ".gitmodules", "components/openrgb/source-lock.json")
        self.commit(self.repo)

    def test_committed_gitlink_matches_repository_source_lock(self):
        lock = builder.read(builder.COMPONENT / "source-lock.json")
        self.assertEqual(builder.verify_openrgb_gitlink(builder.REPO), lock["revision"])

    def test_source_stage_reads_only_from_the_pinned_submodule_commit(self):
        self.repo.mkdir()
        self.git(self.repo, "init", "-q")
        upstream = self.repo / builder.OPENRGB_UPSTREAM
        upstream.mkdir(parents=True)
        self.git(upstream, "init", "-q")
        (upstream / ".gitignore").write_bytes(b"generated.h\n")
        (upstream / "OpenRGB.pro").write_bytes(b"CONFIG += console\n")
        self.git(upstream, "add", ".gitignore", "OpenRGB.pro")
        self.commit(upstream)
        revision = self.git(upstream, "rev-parse", "HEAD")
        self.write(".gitmodules", (
            '[submodule "openrgb-headless"]\n'
            f"    path = {builder.OPENRGB_UPSTREAM}\n    url = {self.source}\n"
        ).encode())
        self.write("components/openrgb/source-lock.json",
                   json.dumps({"repository": self.source, "revision": revision}).encode())
        self.pin_submodule(revision)

        (upstream / "OpenRGB.pro").write_bytes(b"uncommitted source\n")
        (upstream / "generated.h").write_bytes(b"ignored source\n")
        source = builder.checkout_openrgb(self.repo, self.root / "build-source")
        self.assertEqual(self.git(source, "rev-parse", "HEAD"), revision)
        self.assertEqual((source / "OpenRGB.pro").read_text(), "CONFIG += console\n")
        self.assertFalse((source / "generated.h").exists())
        self.assertEqual(self.git(source, "status", "--porcelain"), "")

        self.git(upstream, "add", "OpenRGB.pro")
        self.commit(upstream)
        incorrect = self.git(upstream, "rev-parse", "HEAD")
        with self.assertRaisesRegex(ValueError, "Initialize the pinned OpenRGB checkout"):
            builder.checkout_openrgb(self.repo, self.root / "rejected-source")
        self.pin_submodule(incorrect)
        with self.assertRaisesRegex(ValueError, "gitlink differs"):
            builder.verify_openrgb_gitlink(self.repo)

    @unittest.skipUnless(sys.platform == "win32", "requires Windows cmd.exe")
    def test_hidapi_dev_command_path_can_contain_spaces(self):
        script = self.root / "Visual Studio Tools" / "VsDevCmd.bat"
        script.parent.mkdir()
        script.write_bytes(b'@set "PrismestraDevCmdFixture=%*"\r\n'
                           b'@set "VCToolsVersion=14.44.35207"\r\n'
                           b'@set "WindowsSDKVersion=10.0.26100.0\\"\r\n')
        pins = {"msvc_toolset": "14.44.35207", "windows_sdk": "10.0.26100.0"}
        env = build_hidapi.msvc_environment(script, pins)
        self.assertIn("-vcvars_ver=14.44.35207", env["PRISMESTRADEVCMDFIXTURE"])
        self.assertIn("-winsdk=10.0.26100.0", env["PRISMESTRADEVCMDFIXTURE"])

    def test_build_releases_only_successful_mappings_after_mapping_failure(self):
        source = self.root / "source-parent/source"
        output = self.root / "build-parent/build"
        qt = self.root / "qt-parent/qt"
        with (
            patch.dict(build_openrgb.os.environ, {"SystemRoot": str(self.root)}),
            patch.object(Path, "exists", return_value=False),
            patch.object(build_openrgb.subprocess, "run",
                         side_effect=[None, subprocess.CalledProcessError(1, "subst"), None]) as run,
            self.assertRaises(subprocess.CalledProcessError),
            build_openrgb.mapped_paths(source, output, qt),
        ):
            self.fail("A failed mapping must abort the build")
        subst = self.root / "System32/subst.exe"
        self.assertEqual(run.call_args_list, [
            call([subst, "Z:", source.parent], check=True),
            call([subst, "Y:", output.parent], check=True),
            call([subst, "Z:", "/D"], check=True),
        ])

    @unittest.skipUnless(sys.platform == "win32", "requires Windows file locking")
    def test_build_lock_is_exclusive_and_released_after_failure(self):
        path = self.root / "build.lock"
        with self.assertRaisesRegex(RuntimeError, "fixture"):
            with build_openrgb.build_lock(path):
                with self.assertRaises(OSError), build_openrgb.build_lock(path):
                    self.fail("A second writer acquired the build lock")
                raise RuntimeError("fixture")
        with build_openrgb.build_lock(path):
            self.assertTrue(path.is_file())

    def test_patched_hidapi_staging_requires_exact_build_tools_and_dll(self):
        runtime = self.root / "runtime"
        runtime.mkdir()
        dll = runtime / "hidapi-hotplug.dll"
        dll.write_bytes(b"old baseline DLL")
        archive = self.root / "archives" / f"hidapi-hotplug-{'a' * 40}-source.zip"
        archive.parent.mkdir()
        with ZipFile(archive, "w") as source:
            source.writestr(f"hidapi-hotplug-{'a' * 40}/windows/hid.c", b"pinned fixture source")
        self.component.mkdir(parents=True)
        overlay = self.component / "hidapi-teardown.patch"
        overlay.write_bytes(b"pinned fixture patch")
        lock = self.component / "dependency-lock.json"
        candidate = b"expected rebuilt DLL"
        pins = {
            "source_revision": "a" * 40, "source_archive_sha256": build_hidapi.sha256(archive),
            "patch": overlay.name, "patch_sha256": build_hidapi.sha256(overlay),
            "msvc_toolset": "14.44.35207", "windows_sdk": "10.0.26100.0",
            "sha256": hashlib.sha256(candidate).hexdigest(),
        }
        dependencies = {"files": {dll.name: pins}}
        devcmd = self.root / "VS/Common7/Tools/VsDevCmd.bat"
        env = {"VCTOOLSVERSION": pins["msvc_toolset"], "WINDOWSSDKVERSION": pins["windows_sdk"] + "\\"}

        def fake_build(args, **kwargs):
            if args[1] == "--build":
                result = args[2] / "src/windows/hidapi-hotplug.dll"
                result.parent.mkdir(parents=True)
                result.write_bytes(output_bytes)

        def stage(work):
            builder.stage_pinned_hidapi(runtime, archive.parent, lock, dependencies, work, devcmd)

        with patch.dict(build_hidapi.os.environ, {"ComSpec": "cmd.exe"}), \
             patch.object(build_hidapi.subprocess, "check_output",
                          return_value="VCToolsVersion=15\nWindowsSDKVersion=10.0.26100.0\\\n"):
            with self.assertRaisesRegex(ValueError, "selected MSVC 15"):
                stage(self.root / "drifted-toolset")
        self.assertEqual(dll.read_bytes(), b"old baseline DLL")
        with patch.object(build_hidapi, "msvc_environment", return_value=env), \
             patch.object(build_hidapi.subprocess, "run", side_effect=fake_build) as run:
            output_bytes = b"old baseline DLL"
            with self.assertRaisesRegex(ValueError, "DLL differs"):
                stage(self.root / "drifted-dll")
            self.assertEqual(dll.read_bytes(), b"old baseline DLL")
            output_bytes = candidate
            stage(self.root / "rebuilt-dll")
            self.assertTrue(any("-DCMAKE_SHARED_LINKER_FLAGS=/Brepro" in invocation.args[0]
                                for invocation in run.call_args_list))
        self.assertEqual(dll.read_bytes(), candidate)

    def make_bundle(self, remove=None, change=None, linker=(14, 51), patched_hidapi=False):
        def lock(name, value):
            return self.write("components/openrgb/" + name, json.dumps(value).encode())

        def pin(data):
            return {"sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}

        files = {f"runtime/{name}": name.encode() for name in cache.REQUIRED}
        files["runtime/OpenRGB.exe"] = amd64_fixture(linker)
        patch_bytes = self.write("components/openrgb/test.patch", b"fixture patch")
        files["build/source-lock.json"] = lock("source-lock.json", {
            "repository": self.source, "revision": self.revision, "patch": "test.patch",
            "patch_sha256": pin(patch_bytes)["sha256"],
        })
        dependencies = {
            "PawnIOLib.dll": pin(files["runtime/PawnIOLib.dll"]),
            "hidapi-hotplug.dll": {
                **pin(files["runtime/hidapi-hotplug.dll"]),
                "msvc_toolset": "14.44.35207", "windows_sdk": "10.0.26100.0",
            },
        }
        if patched_hidapi:
            overlay = self.write("components/openrgb/hidapi-teardown.patch", b"fixture HIDAPI patch")
            files["build/hidapi-teardown.patch"] = overlay
            files["runtime/hidapi-hotplug.dll"] = b"fixture rebuilt DLL"
            dependencies["hidapi-hotplug.dll"] = {
                **dependencies["hidapi-hotplug.dll"], **pin(files["runtime/hidapi-hotplug.dll"]),
                "patch": "hidapi-teardown.patch", "patch_sha256": pin(overlay)["sha256"],
            }
        files["build/dependency-lock.json"] = lock("dependency-lock.json", {"files": dependencies})
        files["build/test.patch"] = patch_bytes
        for recipe in cache.RECIPES:
            files["build/" + recipe] = self.write("scripts/components/" + recipe, recipe.encode())
        files["build/VERIFICATION.md"] = self.write("docs/openrgb-component-verification.md", b"verification")
        assets = [f"licenses/{name}" for name in sorted(cache.LICENSES)] + ["source/fixture.zip"]
        files.update({name: name.encode() for name in assets})
        lock("distribution-assets.json", {"files": [{"path": name, **pin(files[name])} for name in assets]})
        self.write("scripts/installer/prerequisites.lock.json",
                   (cache.REPO / "scripts/installer/prerequisites.lock.json").read_bytes())
        if remove:
            del files[remove]
        if change:
            files[change] = b"changed but internally rehashed"
        manifest = {"version": 1, "scope": "packaging_only", "engine_repository": self.source,
                    "engine_revision": self.revision, "engine_sha256": pin(files["runtime/OpenRGB.exe"])["sha256"],
                    "files": [{"path": name, **pin(data)} for name, data in files.items()]}
        bundle = self.root / "component.zip"
        with ZipFile(bundle, "w") as archive:
            archive.writestr("component-manifest.json", json.dumps(manifest))
            for name, data in files.items():
                archive.writestr(name, data)
        return bundle

    def key_fixture(self):
        for path in cache.build_input_pins(cache.REPO):
            self.write(path, (cache.REPO / path).read_bytes())
        self.git(self.repo, "init", "-q")
        pin = builder.read(self.component / "source-lock.json")
        self.pin_submodule(pin["revision"])
        lock = "scripts/installer/prerequisites.lock.json"
        self.write(lock, (cache.REPO / lock).read_bytes())
        tool = self.root / "cl.exe"
        tool.write_bytes(b"fixture")
        return tool

    def test_key_changes_with_image_sdk_and_tool_bytes(self):
        tool = self.key_fixture()
        tools = {"cl": tool}
        baseline = cache.cache_key(self.repo, "win/1", "14.51/26100", tools)
        for image, toolchain in (("win/2", "14.51/26100"), ("win/1", "14.51/26101")):
            self.assertNotEqual(baseline, cache.cache_key(self.repo, image, toolchain, tools))
        tool.write_bytes(b"changed")
        self.assertNotEqual(baseline, cache.cache_key(self.repo, "win/1", "14.51/26100", tools))

    def test_key_ignores_general_workflow_packaging_and_other_prerequisite_pins(self):
        tool = self.key_fixture()
        files = (".github/workflows/windows.yml", "scripts/build_windows_candidate.py",
                 "scripts/package_installer.py", "scripts/package_release.py")
        for path in files:
            self.write(path, b"before")
        key = lambda: cache.cache_key(self.repo, "win/1", "14.51/26100", {"cl": tool})
        baseline = key()
        for path in files:
            self.write(path, b"after")
        lock = "scripts/installer/prerequisites.lock.json"
        pins = json.loads((self.repo / lock).read_bytes())
        pins["packages"]["webview2_x64"]["sha256"] = "b" * 64
        self.write(lock, json.dumps(pins).encode())
        self.assertEqual(key(), baseline)
        pins["minimum_vc_runtime"] = "14.50.0.0"
        self.write(lock, json.dumps(pins).encode())
        self.assertNotEqual(key(), baseline)

    def test_key_covers_openrgb_sources_pinned_inputs_recipes_and_verifier(self):
        tool = self.key_fixture()
        key = lambda: cache.cache_key(self.repo, "win/1", "14.51/26100", {"cl": tool})
        baseline = key()
        paths = (
            ".gitmodules",
            "scripts/build_openrgb_component.py", "scripts/pinned_setup_download.py",
            "scripts/openrgb_cache.py", "scripts/components/build_openrgb.py",
            "scripts/components/build_openrgb_dependencies.py", "scripts/components/build_hidapi.py",
            "scripts/components/test_verify_openrgb_component.py", "scripts/components/test_lighting_only.py",
            "scripts/component_archive.py",
            "components/openrgb/source-lock.json", "components/openrgb/dependency-lock.json",
            "components/openrgb/distribution-assets.json", "components/openrgb/prismestra-pc.patch",
            "components/openrgb/licenses/OpenRGB-GPL-2.0.txt", "docs/openrgb-component-verification.md",
        )
        for path in paths:
            with self.subTest(path=path):
                original = (self.repo / path).read_bytes()
                self.write(path, original + b"\n")
                self.assertNotEqual(key(), baseline)
                self.write(path, original)

    def test_hosted_key_uses_pinned_visual_studio_and_all_tool_paths(self):
        vs = self.root / "visual-studio"
        sdk = self.root / "sdk"
        crt = self.root / "crt"
        vsdevcmd = vs / "Common7/Tools/VsDevCmd.bat"
        env = dict(ImageOS="win22", ImageVersion="image", RUNNER_ARCH="X64", VSDEVCMD=str(vsdevcmd),
                   PATH="tools", ProgramFiles=str(self.root), SystemRoot=str(self.root))
        selected = dict(VCTOOLSVERSION="14.44.35207\\", WINDOWSSDKVERSION="10.0.26100.0\\",
                        VCTOOLSINSTALLDIR=str(vs), WINDOWSSDKDIR=str(sdk), VCTOOLSREDISTDIR=str(crt))
        lock = builder.read(builder.COMPONENT / "dependency-lock.json")
        git = self.root / "git.exe"
        with (
            patch.object(cache, "read_json", return_value=(lock, b"")),
            patch.object(cache, "msvc_environment", return_value=selected) as environment,
            patch.object(cache.shutil, "which", return_value=str(git)),
            patch.object(cache, "cache_key", return_value=self.key) as hash_inputs,
        ):
            self.assertEqual(cache.hosted_cache_key(self.repo, env), self.key)
        environment.assert_called_once_with(vsdevcmd, lock["files"]["hidapi-hotplug.dll"])
        repo, image, toolchain, tools = hash_inputs.call_args.args
        self.assertEqual((repo, image, toolchain), (self.repo, "win22/image", "14.44.35207\\/10.0.26100.0\\"))
        self.assertEqual(set(tools), {"vsdevcmd", "git", "cl", "link", "lib", "rc", "mt", "cmake", "ninja",
                                     "msvcp140", "msvcp140_codecvt_ids", "vcruntime140", "vcruntime140_1", "7z",
                                     "python", "subst"})
        self.assertEqual(tools["git"], git)
        self.assertEqual(tools["python"], Path(sys.executable))
        self.assertEqual(tools["subst"], self.root / "System32/subst.exe")
        self.assertEqual(tools["rc"], sdk / "bin/10.0.26100.0/x64/rc.exe")
        self.assertEqual(tools["cmake"], vs / "Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe")

    def test_complete_component_round_trip_and_exact_key(self):
        original = self.make_bundle()
        cache.save(self.cache, self.key, original)
        restored = cache.restore(self.cache, self.key, self.root, self.repo)
        self.assertEqual(restored.read_bytes(), original.read_bytes())
        with self.assertRaisesRegex(ValueError, "exact build key"):
            cache.restore(self.cache, self.key + "x", self.root, self.repo)
        with restored.open("ab") as stream:
            stream.write(b"altered")
        with self.assertRaisesRegex(ValueError, "unpinned file"):
            cache.restore(self.cache, self.key, self.root, self.repo)

    def test_self_consistent_zip_cannot_omit_a_pinned_source(self):
        cache.save(self.cache, self.key, self.make_bundle(remove="source/fixture.zip"))
        with self.assertRaisesRegex(ValueError, "incomplete"):
            cache.restore(self.cache, self.key, self.root, self.repo)

    def test_self_consistent_zip_cannot_change_a_pinned_dependency(self):
        cache.save(self.cache, self.key, self.make_bundle(change="runtime/PawnIOLib.dll"))
        with self.assertRaisesRegex(ValueError, "dependency differs"):
            cache.restore(self.cache, self.key, self.root, self.repo)

    def test_old_cache_with_same_engine_revision_cannot_supply_new_dependency(self):
        cache.save(self.cache, self.key, self.make_bundle())
        self.make_bundle(patched_hidapi=True)
        with self.assertRaisesRegex(ValueError, "incomplete"):
            cache.restore(self.cache, self.key, self.root, self.repo)

    def test_cache_requires_exact_hidapi_overlay_and_rebuilt_dll(self):
        for change, remove, error in (
            (None, "build/hidapi-teardown.patch", "incomplete"),
            ("build/hidapi-teardown.patch", None, "member differs"),
            ("runtime/hidapi-hotplug.dll", None, "dependency differs"),
        ):
            with self.subTest(change=change, remove=remove):
                bundle = self.make_bundle(change=change, remove=remove, patched_hidapi=True)
                location = self.root / ("cache-" + error.replace(" ", "-"))
                cache.save(location, self.key, bundle)
                with self.assertRaisesRegex(ValueError, error):
                    cache.restore(location, self.key, self.root, self.repo)

    def test_hidapi_overlay_cannot_shadow_the_openrgb_patch(self):
        bundle = self.make_bundle(patched_hidapi=True)
        with ZipFile(bundle) as archive:
            manifest = json.loads(archive.read("component-manifest.json"))
        path = self.component / "dependency-lock.json"
        dependencies = json.loads(path.read_bytes())
        dependencies["files"]["hidapi-hotplug.dll"].update(
            patch="test.patch", patch_sha256=verifier.fingerprint(self.component / "test.patch")["sha256"],
        )
        path.write_text(json.dumps(dependencies), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "collides with an existing build member"):
            cache.verify_members(manifest, self.repo)

    def test_restored_engine_must_fit_the_runtime_floor(self):
        cache.save(self.cache, self.key, self.make_bundle(linker=(14, 52)))
        with self.assertRaisesRegex(ValueError, "exceeds minimum VC runtime"):
            cache.restore(self.cache, self.key, self.root, self.repo)

    def test_candidate_uses_the_cold_path_for_a_bad_cache(self):
        original = self.make_bundle()
        cache.save(self.cache, self.key, original)
        with (self.cache / cache.BUNDLE).open("ab") as stream:
            stream.write(b"altered")
        with patch.object(candidate, "build_component", return_value=original) as build:
            result = candidate.load_or_build_component(self.root, self.root / "vs.bat", self.cache, self.key)
        self.assertEqual(result, original)
        build.assert_called_once_with(self.root, self.root / "vs.bat")
        receipt = json.loads((self.cache / cache.RECEIPT).read_bytes())
        self.assertEqual(receipt["key"], self.key)
        self.assertFalse((self.root / cache.READY).exists())

    def test_github_candidate_modes_keep_the_existing_artifact_contract(self):
        output = self.root / "prismestra-candidate"
        sums = output / "candidate/SHA256SUMS.txt"
        sums.parent.mkdir(parents=True)
        sums.write_bytes(b"fixture")
        flags = self.root / "github-output"
        env = {
            "RUNNER_TEMP": str(self.root), "VSDEVCMD": str(self.root / "vs.bat"),
            "GITHUB_SHA": self.revision, "GITHUB_RUN_ATTEMPT": "3",
            "GITHUB_OUTPUT": str(flags), "INSTALLER_VERSION": "0.2.5.0",
            "RUSTUP_TOOLCHAIN": "pinned-toolchain", "OPENRGB_CACHE_KEY": self.key,
        }
        cases = (
            ("pull_request", {"OPENRGB_HIT": "true"}, "pr_check", True, False),
            ("pull_request", {"PR_LIGHT_ONLY": "true"}, "light_only", False, False),
            ("push", {"PRODUCTION_ONLY": "true", "OPENRGB_WRITE": "true"}, "release_minimum", True, False),
            ("workflow_dispatch", {}, None, True, True),
            ("workflow_dispatch", {"OPENRGB_ONLY": "true", "OPENRGB_WRITE": "true"}, "openrgb_only", False, False),
        )
        for event, extra, mode, emits_artifact, emits_fixtures in cases:
            with self.subTest(event=event, mode=mode), patch.dict(
                candidate.os.environ, {**env, **extra, "GITHUB_EVENT_NAME": event}, clear=True,
            ), patch.object(candidate, "build") as build, patch.object(candidate, "run") as run:
                flags.write_text("")
                candidate.main(["--github-step", "build"])
                args, _, cache_path, key = build.call_args.args
                if mode:
                    self.assertTrue(getattr(args, mode))
                expects_cache = bool(extra.get("OPENRGB_HIT") or extra.get("OPENRGB_WRITE"))
                self.assertEqual(key, self.key if expects_cache else None)
                self.assertEqual(cache_path, self.root / "prismestra-openrgb-cache" if expects_cache else None)
                if mode == "openrgb_only":
                    run.assert_not_called()
                else:
                    run.assert_called_once_with("rustup", "toolchain", "install", "pinned-toolchain", "--profile", "minimal")
                outputs = dict(line.split("=", 1) for line in flags.read_text().splitlines())
                self.assertEqual(outputs["openrgb_cache_ready"], "False")
                self.assertEqual(outputs.get("candidate"), "prismestra-compiled-3" if emits_artifact else None)
                self.assertEqual(outputs.get("fixtures"), "prismestra-lifecycle-inputs-3" if emits_fixtures else None)
                self.assertEqual(outputs.get("sums_sha256"), hashlib.sha256(b"fixture").hexdigest()
                                 if emits_artifact else None)
        with self.assertRaisesRegex(ValueError, "fingerprinted hosted master"):
            candidate.github_build_args({**env, "OPENRGB_ONLY": "true", "OPENRGB_HIT": "true"})

    def test_github_version_revalidates_exact_stable_asset(self):
        env = {"GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REPOSITORY": "376east/prismestra",
               "REQUESTED_INSTALLER_VERSION": "auto", "TEST_STABLE_UPGRADE": "true"}
        pin = candidate.read(candidate.INSTALLER / "stable-upgrade-baseline.lock.json")
        stable = pin["version"].removesuffix(".0")
        asset = {"name": pin["file"], "state": "uploaded", "digest": f"sha256:{pin['sha256']}",
                 "size": pin["size"], "browser_download_url": pin["source"]}
        latest = {"tag_name": f"v{stable}", "assets": [asset]}
        with patch.object(candidate.subprocess, "check_output") as gh:
            self.assertEqual(candidate.github_version({"GITHUB_EVENT_NAME": "pull_request"}), "0.0.0.1")
            gh.assert_not_called()
            gh.return_value = json.dumps(latest).encode()
            self.assertEqual(candidate.github_version(env), f"{stable}.1")
            with self.assertRaisesRegex(ValueError, "newer than"):
                candidate.github_version({**env, "REQUESTED_INSTALLER_VERSION": pin["version"]})
            asset["digest"] = "sha256:" + "0" * 64
            gh.return_value = json.dumps(latest).encode()
            with self.assertRaisesRegex(ValueError, "baseline pin"):
                candidate.github_version(env)
            with self.assertRaisesRegex(ValueError, "baseline pin"):
                candidate.github_version({**env, "GITHUB_EVENT_NAME": "push", "TEST_STABLE_UPGRADE": "false"})
            self.assertEqual(candidate.github_version({**env, "TEST_STABLE_UPGRADE": "false"}), f"{stable}.1")

    def test_candidate_passes_the_exact_cli_cache_key_after_fetching_prerequisites(self):
        output = self.root / "output"
        vsdevcmd = self.root / "VsDevCmd.bat"
        vsdevcmd.touch()
        argv = ["build_windows_candidate.py", "--commit", "a" * 40, "--version", "0.1.0.8",
                "--output", str(output), "--vsdevcmd", str(vsdevcmd),
                "--openrgb-cache", str(self.cache), "--openrgb-cache-key", self.key]
        with (
            patch.object(sys, "argv", argv),
            patch("package_release.clean_commit"),
            patch.object(candidate, "verify_openrgb_gitlink"),
            patch.multiple(candidate, fetch=DEFAULT, checkout=DEFAULT, run=DEFAULT,
                           install_inno=DEFAULT, load_or_build_component=DEFAULT,
                           package_candidate=DEFAULT) as stages,
        ):
            candidate.main()
        stages["load_or_build_component"].assert_called_once_with(
            output.resolve(), vsdevcmd.resolve(), self.cache, self.key, write_cache=False)

    def test_light_pr_does_not_fetch_offline_webview_or_pawnio_sources(self):
        output = self.root / "output"
        vsdevcmd = self.root / "VsDevCmd.bat"
        vsdevcmd.touch()
        argv = ["build_windows_candidate.py", "--commit", "a" * 40, "--version", "0.0.0.1",
                "--output", str(output), "--vsdevcmd", str(vsdevcmd), "--pr-check", "--light-only"]
        with (
            patch.object(sys, "argv", argv),
            patch("package_release.clean_commit"),
            patch.object(candidate, "verify_openrgb_gitlink"),
            patch.multiple(candidate, fetch=DEFAULT, checkout=DEFAULT, run=DEFAULT,
                           install_inno=DEFAULT, load_or_build_component=DEFAULT,
                           package_candidate=DEFAULT) as stages,
        ):
            candidate.main()
        self.assertNotIn("MicrosoftEdgeWebView2RuntimeInstallerX64.exe",
                         [call.args[1] for call in stages["fetch"].call_args_list])
        stages["checkout"].assert_not_called()
        self.assertEqual(stages["package_candidate"].call_args.kwargs,
                         dict(release_minimum=True, pr_check=True, light_only=True))

    def test_openrgb_only_verifies_new_cache_without_entering_setup_packaging(self):
        source = self.make_bundle()
        output = self.root / "output"
        vsdevcmd = self.root / "VsDevCmd.bat"
        vsdevcmd.touch()
        argv = ["build_windows_candidate.py", "--commit", "a" * 40, "--openrgb-only",
                "--output", str(output), "--vsdevcmd", str(vsdevcmd),
                "--openrgb-cache", str(self.cache), "--openrgb-cache-key", self.key, "--write-openrgb-cache"]
        restore = cache.restore
        with (
            patch.object(sys, "argv", argv),
            patch("package_release.clean_commit"),
            patch.object(candidate, "verify_openrgb_gitlink"),
            patch.object(cache, "restore", side_effect=lambda *args: restore(*args, repo=self.repo)) as verify,
            patch.multiple(candidate, fetch=DEFAULT, checkout=DEFAULT, run=DEFAULT,
                           build_component=DEFAULT, package_candidate=DEFAULT) as stages,
        ):
            stages["build_component"].return_value = source
            candidate.main()
        stages["build_component"].assert_called_once_with(output.resolve(), vsdevcmd.resolve())
        verify.assert_called_once_with(self.cache, self.key, output.resolve())
        for name in ("fetch", "checkout", "run", "package_candidate"):
            stages[name].assert_not_called()
        self.assertTrue((output / cache.READY).is_file())

    def test_read_only_cache_miss_builds_without_staging_a_cache_entry(self):
        original = self.make_bundle()
        with patch.object(candidate, "build_component", return_value=original) as build:
            result = candidate.load_or_build_component(self.root, self.root / "vs.bat", self.cache, self.key)
        build.assert_called_once()
        self.assertEqual(result, original)
        self.assertFalse(self.cache.exists())
        self.assertFalse((self.root / cache.READY).exists())

    def test_candidate_only_queues_a_new_cache_after_a_cold_build(self):
        original = self.make_bundle()
        downloads = self.root / "downloads"
        downloads.mkdir()
        with ZipFile(downloads / "jom.zip", "w") as archive:
            archive.writestr("jom.exe", b"fixture")

        source = self.root / "openrgb-source"
        patch_path = self.component / "test.patch"
        locked_digest = builder.read(self.component / "source-lock.json")["patch_sha256"]
        sha256 = builder.sha256
        vsdevcmd = self.root / "vs.bat"
        environment = {"VCTOOLSINSTALLDIR": str(self.root / "MSVC Toolset")}
        ene_work = self.root / "ene-smbus-test"
        calls = []

        def run(exe, *args, cwd=None, env=None):
            if exe == "git":
                calls.append(call(exe, *args))
            elif exe.name == "cl.exe":
                self.assertEqual(exe, Path(environment["VCTOOLSINSTALLDIR"]) / "bin/Hostx64/x64/cl.exe")
                self.assertEqual((cwd, env), (ene_work, environment))
                self.assertIn("/DWIN32", args)
                source_files = [(cwd / arg).resolve() for arg in args if isinstance(arg, Path) and arg.suffix == ".cpp"]
                self.assertEqual(source_files, [
                    source / "tests/ENESMBusInterfaceTest.cpp",
                    source / "Controllers/ENESMBusController/ENESMBusInterface/ENESMBusInterface_i2c_smbus.cpp",
                    source / "i2c_smbus/i2c_smbus.cpp",
                ])
                calls.append(call("compile ENE fixture"))
            elif exe == ene_work / "ENESMBusInterfaceTest.exe":
                self.assertEqual((cwd, env), (ene_work, environment))
                fetch.assert_not_called()
                calls.append(call("run ENE fixture"))
            elif exe.name == "7z.exe":
                qmake = self.root / "qt/bin/qmake.exe"
                qmake.parent.mkdir(parents=True)
                qmake.touch()
            else:
                self.fail(f"unexpected subprocess: {exe}")

        def recipe(name, *args):
            calls.append(call(name))
            if name == "components/build_openrgb.py":
                self.assertEqual(args, (
                    "--source-root", source, "--build-root", self.root / "openrgb-build",
                    "--qt-root", self.root / "qt", "--jom", self.root / "jom/jom.exe", "--vsdevcmd", vsdevcmd,
                    "--msvc-toolset", "14.44.35207", "--windows-sdk", "10.0.26100.0",
                ))
                exe_file = self.root / "openrgb-build/release/OpenRGB.exe"
                exe_file.parent.mkdir(parents=True)
                exe_file.write_bytes(amd64_fixture())
            if name == "components/package_openrgb_component.py":
                supplied = args[args.index("--patch") + 1]
                self.assertEqual(supplied, patch_path)
                self.assertEqual(sha256(supplied), locked_digest)
                args[args.index("--output") + 1].write_bytes(original.read_bytes())
            if name in ("components/test_parent_pipe.py", "components/test_lighting_only.py"):
                self.assertEqual(args[args.index("--exe") + 1], self.root / "runtime/OpenRGB.exe")
                with ZipFile(original) as archive:
                    engine_sha256 = json.loads(archive.read("component-manifest.json"))["engine_sha256"]
                self.assertEqual(args[args.index("--sha256") + 1], engine_sha256)

        with (
            patch.dict(builder.os.environ, {"ProgramFiles": str(self.root)}),
            patch.multiple(builder, COMPONENT=self.component, run=run, recipe=recipe),
            patch.object(builder, "checkout_openrgb", return_value=source),
            patch.object(builder, "fetch", side_effect=lambda _, name, *pin: downloads / name) as fetch,
            patch.object(build_hidapi, "msvc_environment", return_value=environment),
            patch.object(builder, "stage_sources") as stage_sources,
            patch.object(builder, "stage_runtime", side_effect=lambda _, runtime, __: runtime.mkdir()),
            patch.object(builder, "stage_pinned_pawnio") as stage_pawnio,
            patch.object(verifier, "working_diff", return_value=patch_path.read_bytes()) as exported,
        ):
            result = candidate.load_or_build_component(self.root, vsdevcmd, self.cache, self.key, write_cache=True)
        exported.assert_called_once_with(source)
        stage_sources.assert_called_once_with(self.root / "component-sources",
                                              self.component / "distribution-assets.json")
        stage_pawnio.assert_called_once()
        self.assertEqual([args.args[1] for args in fetch.call_args_list], ["jom.zip", "qtbase.7z"])
        self.assertEqual(calls, [
            call("git", "-C", source, "apply", "--check", patch_path),
            call("git", "-C", source, "apply", patch_path),
            call("git", "-C", source, "add", "--intent-to-add", "--all"),
            call("compile ENE fixture"),
            call("run ENE fixture"),
            call("components/build_openrgb.py"),
            call("components/verify_openrgb_component.py"),
            call("components/package_openrgb_component.py"),
            call("components/test_parent_pipe.py"),
            call("components/test_lighting_only.py"),
        ])
        self.assertEqual(result, self.root / builder.BUNDLE)
        self.assertTrue((self.root / cache.READY).is_file())
        self.assertEqual(cache.restore(self.cache, self.key, self.root, self.repo).read_bytes(), original.read_bytes())

    def test_candidate_skips_the_build_after_validated_restore(self):
        original = self.make_bundle()
        cache.save(self.cache, self.key, original)
        restore = cache.restore
        with (
            patch.object(cache, "restore", side_effect=lambda *args: restore(*args, repo=self.repo)),
            patch.object(candidate, "build_component") as build,
        ):
            result = candidate.load_or_build_component(self.root, self.root / "vs.bat", self.cache, self.key)
        build.assert_not_called()
        self.assertEqual(result.read_bytes(), original.read_bytes())
        self.assertFalse((self.root / cache.READY).exists())


if __name__ == "__main__":
    unittest.main()
