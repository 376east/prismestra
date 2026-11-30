import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import sys
import unittest
from unittest.mock import patch
import zipfile

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("package_release", Path(__file__).with_name("package_release.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class PackageChecks(unittest.TestCase):
    def test_portable_zip_contains_the_committed_guides(self):
        repo = Path(__file__).resolve().parent.parent
        guides = {
            "docs/managed-openrgb.md": "managed-openrgb.md",
            "docs/portable-launch.md": "PORTABLE-LAUNCH.md",
        }
        tree = subprocess.check_output(["git", "ls-tree", "-z", "HEAD", "--", *guides], cwd=repo)
        entries = {}
        for record in tree.decode("utf-8").split("\0"):
            if record:
                metadata, path = record.split("\t", 1)
                entries[path] = metadata.split()

        for path in guides:
            self.assertIn(path, entries, f"Missing release guide in HEAD: {path}")
            mode, object_type, _ = entries[path]
            self.assertIn((mode, object_type), (("100644", "blob"), ("100755", "blob")),
                          f"Release guide must be a regular file in HEAD: {path}")

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, binary = root / "prismestra-source", root / "Prismestra"
            binary.mkdir()
            git_archive = root / "tracked-source.zip"
            subprocess.run(["git", "archive", "--format=zip", f"--output={git_archive}",
                            "HEAD", "--", *guides], cwd=repo, check=True)
            with zipfile.ZipFile(git_archive) as archive:
                for path in guides:
                    self.assertIn(path, archive.namelist(), f"Release guide missing from git archive: {path}")
                # The packager copies the exported bytes, including Git's text conversion.
                expected = {name: archive.read(path) for path, name in guides.items()}
                archive.extractall(source)

            hashes = release.copy_launch_files(source, binary)
            self.assertEqual(hashes, {name: hashlib.sha256(data).hexdigest() for name, data in expected.items()})
            portable_zip = root / "portable.zip"
            release.write_zip(binary, portable_zip)
            with zipfile.ZipFile(portable_zip) as archive:
                self.assertCountEqual(archive.namelist(), [f"Prismestra/{name}" for name in expected])
                for name, data in expected.items():
                    self.assertEqual(archive.read(f"Prismestra/{name}"), data, name)

    def test_portable_zip_excludes_shell_scripts_and_preserves_existing_helper_state(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, binary = root / "prismestra-source", root / "Prismestra"
            portable = source / "scripts/portable"
            portable.mkdir(parents=True)
            (source / "docs").mkdir()
            binary.mkdir()
            for name in ("Launch Prismestra.ps1", "Open Prismestra.cmd", "Start saved scene.cmd", "Configure OpenRGB.ps1"):
                (portable / name).write_text(name, encoding="utf-8")
            (source / "docs/portable-launch.md").write_text("instructions", encoding="utf-8")
            (source / "docs/managed-openrgb.md").write_text("backend instructions", encoding="utf-8")
            (portable / "lighting-local.json").write_text("private bindings", encoding="utf-8")
            (portable / "profile.json").write_text("personal scene", encoding="utf-8")
            hashes = release.copy_launch_files(source, binary)
            self.assertEqual(set(hashes), {"managed-openrgb.md", "PORTABLE-LAUNCH.md"})
            self.assertEqual(set(p.name for p in binary.iterdir()), set(hashes))
            for name, digest in hashes.items():
                self.assertEqual(digest, release.sha256(binary / name))

            (binary / "Prismestra.exe").write_bytes(b"new portable executable")
            old_root = root / "existing" / binary.name
            existing = {
                "data/profile.json": b"saved profile",
                "data/state/lighting-local.json": b"saved bindings",
                "data/state/managed-openrgb.json": b"pinned backend configuration",
                "data/state/backend-task.json": b"authorized task reference",
            }
            for name, contents in existing.items():
                path = old_root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(contents)
            portable_exe = old_root / "Prismestra.exe"
            portable_exe.write_bytes(b"previous portable executable")
            previous_exe = portable_exe.read_bytes()
            archive = root / "update.zip"
            release.write_zip(binary, archive)
            with zipfile.ZipFile(archive) as package:
                self.assertEqual(set(package.namelist()),
                                 {f"{binary.name}/{name}" for name in [*hashes, "Prismestra.exe"]})
                package.extractall(old_root.parent)
            self.assertEqual(portable_exe.read_bytes(), b"new portable executable")
            for name, contents in existing.items():
                self.assertEqual((old_root / name).read_bytes(), contents)

            portable_exe.write_bytes(previous_exe)
            self.assertEqual(portable_exe.read_bytes(), b"previous portable executable")
            for name, contents in existing.items():
                self.assertEqual((old_root / name).read_bytes(), contents)

            source_archive = root / "source.zip"
            release.write_zip(source, source_archive)
            with zipfile.ZipFile(source_archive) as package:
                self.assertEqual(package.read(f"{source.name}/scripts/portable/Configure OpenRGB.ps1"),
                                 b"Configure OpenRGB.ps1")

    def test_retain_binary_zip_copies_the_checked_archive_without_repacking(self):
        manifest = {"version": "0.1.0", "commit": "a" * 40, "target": "x86_64-pc-windows-msvc"}
        filename = "prismestra-0.1.0-aaaaaaaaaaaa-x86_64-pc-windows-msvc.zip"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "portable"
            archive = root / filename
            with zipfile.ZipFile(archive, "w") as package:
                package.writestr("Prismestra/Prismestra.exe", b"matching Setup payload")
            original = archive.read_bytes()
            checksum = f"{release.sha256(archive)}  {filename}\n"
            (root / "SHA256SUMS.txt").write_text(checksum + "old  source.zip\n", encoding="utf-8")
            release.retain_binary_zip(root, output, manifest)
            self.assertEqual({p.name for p in output.iterdir()}, {filename, "SHA256SUMS.txt"})
            self.assertEqual((output / filename).read_bytes(), original)
            self.assertEqual((output / "SHA256SUMS.txt").read_text(encoding="utf-8"), checksum)
            archive.write_bytes(original + b"changed")
            rejected = root / "rejected"
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                release.retain_binary_zip(root, rejected, manifest)
            self.assertFalse(rejected.exists())

    def test_missing_portable_launch_file_fails_before_partial_copy(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, binary = root / "source", root / "binary"
            source.mkdir()
            binary.mkdir()
            with self.assertRaisesRegex(ValueError, "release launch file"):
                release.copy_launch_files(source, binary)
            self.assertEqual(list(binary.iterdir()), [])

    def test_manifest_does_not_publish_local_paths_or_package_ids(self):
        package = dict(name="example", version="1.0", license="MIT", repository=None,
                       source=None, manifest_path="C:/Users/private/secret/Cargo.toml",
                       id="path+file:///C:/private/example", license_file=None)
        encoded = json.dumps(release.inventory({"packages": [package]}))
        self.assertNotIn("private", encoded)
        self.assertNotIn("manifest_path", encoded)

    def test_missing_license_is_an_error(self):
        with self.assertRaisesRegex(ValueError, "Missing license"):
            release.inventory({"packages": [dict(name="unknown", license=None)]})

    def test_unreviewed_or_apache_only_license_cannot_enter_gpl2_distribution(self):
        for license_name in ("Apache-2.0", "Unknown-1.0"):
            with self.assertRaisesRegex(ValueError, "Review license"):
                release.inventory({"packages": [dict(name="example", license=license_name)]})

    def test_dual_license_selection_preserves_additional_terms(self):
        entries = release.inventory({"packages": [
            dict(name="example", version="1", license="(MIT OR Apache-2.0) AND IJG")
        ]})
        self.assertEqual(entries[0]["distribution_license"], "MIT AND IJG")

    def test_flume_legacy_dual_license_spelling_selects_mit(self):
        entries = release.inventory({"packages": [
            dict(name="flume", version="0.12.0", license="Apache-2.0/MIT"),
            dict(name="if-addrs", version="0.15.0", license="MIT OR BSD-3-Clause"),
        ]})
        self.assertEqual([entry["distribution_license"] for entry in entries], ["MIT", "MIT"])

    def test_dirty_or_changed_checkout_is_rejected(self):
        expected = "a" * 40
        for outputs in (["b" * 40], [expected, "?? private.json"]):
            with patch.object(release, "run", side_effect=outputs):
                with self.assertRaises(ValueError):
                    release.clean_commit(Path("."), expected)

    def test_zip_contains_only_the_selected_directory_and_cannot_overwrite(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            selected = root / "Prismestra"
            selected.mkdir()
            (selected / "LICENSE").write_text("license", encoding="utf-8")
            (root / "private.json").write_text("secret", encoding="utf-8")
            archive = root / "release.zip"
            release.write_zip(selected, archive)
            with zipfile.ZipFile(archive) as output:
                self.assertEqual(output.namelist(), ["Prismestra/LICENSE"])
                self.assertEqual(output.read("Prismestra/LICENSE"), b"license")
            with self.assertRaises(FileExistsError):
                release.write_zip(selected, archive)

    def test_authors_grants_and_nested_license_notices_are_retained(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "AUTHORS").write_text("copyright and permission", encoding="utf-8")
            nested = root / "LICENSES"
            nested.mkdir()
            (nested / "MIT.txt").write_text("MIT text", encoding="utf-8")
            (root / "unrelated.rs").write_text("source", encoding="utf-8")
            self.assertEqual([p.relative_to(root).as_posix() for p in release.notice_files(root)],
                             ["AUTHORS", "LICENSES/MIT.txt"])

    def test_embedded_build_paths_block_distribution_in_both_encodings(self):
        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary) / "source"
            executable = Path(temporary) / "app.exe"
            for encoding in ("utf-8", "utf-16-le"):
                executable.write_bytes(b"MZ" + str(source).encode(encoding))
                with self.assertRaisesRegex(ValueError, "build-host path"):
                    release.check_build_paths(executable, source)
            executable.write_bytes(b"MZopaque executable data")
            release.check_build_paths(executable, source)


if __name__ == "__main__":
    unittest.main()
