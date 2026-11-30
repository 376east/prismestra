"""Check OpenRGB catalog extraction from the pinned build and release sources."""

import hashlib
from io import BytesIO
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

from build_device_model_catalog import ENE_SMBUS_INTERFACE, patch_exclusions


class PatchExclusionsTest(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def lock_for(self, controller_change):
        patch = b'+    SOURCES -= $$files("Controllers/PhilipsHueController/*.cpp")\n'
        patch += controller_change.encode("utf-8")
        (self.root / "backend.patch").write_bytes(patch)
        lock_path = self.root / "source-lock.json"
        lock_path.write_text(json.dumps({
            "patch": "backend.patch",
            "patch_sha256": hashlib.sha256(patch).hexdigest(),
            "configuration": ["prismestra_pc_backend"],
        }), encoding="utf-8")
        return lock_path

    def test_ene_transport_only_patch_keeps_existing_catalog_exclusions(self):
        lock = self.lock_for(f"diff --git a/{ENE_SMBUS_INTERFACE} b/{ENE_SMBUS_INTERFACE}\n+    return;\n")
        self.assertEqual(patch_exclusions(lock)[1], ["Controllers/PhilipsHueController/*.cpp"])

    def test_ene_exception_does_not_allow_detector_changes(self):
        detector = "Controllers/ENESMBusController/ENESMBusControllerDetect.cpp"
        for change in (
            f"diff --git a/{detector} b/{detector}\n+    return;\n",
            f"diff --git a/{ENE_SMBUS_INTERFACE} b/{detector}\n",
            f"diff --git a/{ENE_SMBUS_INTERFACE} b/{ENE_SMBUS_INTERFACE}\n+REGISTER_I2C_DETECTOR(name, Detect)\n",
            "-#define REGISTER_I2C_DETECTOR(name, Detect)\n",
        ):
            with self.subTest(change=change):
                with self.assertRaisesRegex(ValueError, "patched OpenRGB detector definitions"):
                    patch_exclusions(self.lock_for(change))


def archive_bytes(files):
    output = BytesIO()
    with ZipFile(output, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)
    return output.getvalue()


class ReleaseSourcesTest(unittest.TestCase):
    revision = "a" * 40
    repository = "https://github.com/example/openrgb-headless"
    detector = "Controllers/TestController/TestControllerDetect.cpp"

    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.output = self.root / "site/devices/openrgb.json"

    def release_sources(self, *, wrong_component_pin=False):
        qmk = "Controllers/QMKController/QMKKeychronController"
        source_files = {
            "DetectionManager.h": "#define REGISTER_HID_DETECTOR(name, ...)\n",
            self.detector: 'REGISTER_HID_DETECTOR("Test Keyboard", Detect, 0x1234, 0x5678)\n',
            "Controllers/PhilipsHueController/Excluded.cpp": 'REGISTER_HID_DETECTOR("Excluded", Detect, 0x1234, 0x5679)\n',
            "Controllers/GigabyteRGBFusion2USBController/GigabyteFusion2USB_Devices.cpp":
                "const gb_fusion2_device* gb_fusion2_device_list_data[] = {};",
            "Controllers/GigabyteRGBFusion2SMBusController/GigabyteRGBFusion2SMBusControllerDetect.cpp":
                'json rgb_fusion_2_smbus_motherboards[] = {"Test Board"};',
            "Controllers/CorsairDRAMController/CorsairDRAMDevices.cpp": "corsair_dram_device* device_list[] = {\n};",
            "Controllers/NVIDIAIlluminationController/NVIDIAIlluminationControllerDetect_Windows_Linux.cpp":
                "nv_gpu_pci_device device_list[] = {\n};",
            "Controllers/CorsairHydroController/CorsairHydroControllerDetect.cpp": "corsair_hydro_device device_list[] = {\n};",
            "Controllers/ThrustmasterSolController/ThrustmasterSolControllerDetect.cpp": "thrustmaster_sol_device device_list[] = {\n};",
            f"{qmk}/QMKKeychronController_Devices.cpp": """/*
| 0x0106 Keychron Q1V2 ANSI |
*/
keychron_patch fixture = { PID_FIXTURE, 0 };
keychron_patch* const keychron_patches[] = {
    &fixture,
};
""",
            f"{qmk}/QMKKeychronController_Devices.h": "#define PID_FIXTURE 0x0106\n",
            f"{qmk}/QMKKeychronController.h": "",
        }
        msi = "Controllers/MSIMotherboardController/MSIMotherboard{0}Controller/MSIMotherboard{0}Controller.cpp"
        source_files.update({
            msi.format(162): "",
            msi.format(185): "",
            msi.format(761): "std::string board_names[] = {\n};\nconfig board_configs[] = {\n};",
        })
        source = archive_bytes({f"openrgb-headless-{self.revision}/{name}": data for name, data in source_files.items()})
        patch = b'+    SOURCES -= $$files("Controllers/PhilipsHueController/*.cpp")\n'
        # The extractor reads only the DOS header, the PE offset and the AMD64 machine signature.
        engine = b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0\x64\x86"
        component_files = {
            "runtime/OpenRGB.exe": engine,
            f"source/openrgb-headless-{self.revision}-source.zip": source,
            "build/backend.patch": patch,
            "build/source-lock.json": json.dumps({
                "revision": self.revision,
                "repository": self.repository,
                "configuration": ["prismestra_pc_backend"],
                "patch": "backend.patch",
                "patch_sha256": hashlib.sha256(patch).hexdigest(),
            }).encode(),
        }
        component = archive_bytes({**component_files, "component-manifest.json": json.dumps({
            "version": 1,
            "scope": "packaging_only",
            "engine_revision": self.revision,
            "engine_sha256": hashlib.sha256(engine).hexdigest(),
            "files": [
                {"path": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
                for name, data in component_files.items()
            ],
        })})
        release = self.root / "Prismestra-Sources-Test.zip"
        release.write_bytes(archive_bytes({
            "source-manifest.json": json.dumps({"openrgb_component": {
                "file": "component.zip",
                "sha256": "0" * 64 if wrong_component_pin else hashlib.sha256(component).hexdigest(),
            }}),
            "openrgb/component.zip": component,
        }))
        return release

    def generate(self, release):
        script = Path(__file__).with_name("build_device_model_catalog.py")
        return subprocess.run(
            [sys.executable, str(script), str(release), "--release-sources", "--output", str(self.output)],
            capture_output=True, text=True,
        )

    def test_release_sources_cli_generates_catalog_from_the_packaged_revision(self):
        result = self.generate(self.release_sources())
        self.assertEqual(result.returncode, 0, result.stderr)
        catalog = json.loads(self.output.read_bytes())
        self.assertEqual(catalog["revision"], self.revision)
        self.assertEqual(catalog["source"], f"{self.repository}/tree/{self.revision}")
        devices = {device["name"]: device for device in catalog["devices"]}
        self.assertEqual(devices.keys(), {"Test Keyboard", "Gigabyte Test Board", "Keychron Q1 V2 ANSI"})
        self.assertEqual(devices["Test Keyboard"], {
            "name": "Test Keyboard",
            "connection": "HID",
            "aliases": ["1234:5678"],
            "source": f"{self.repository}/blob/{self.revision}/{self.detector}#L1",
        })
        self.assertIn("3434:0106", devices["Keychron Q1 V2 ANSI"]["aliases"])

    def test_release_sources_cli_rejects_an_unpinned_component(self):
        result = self.generate(self.release_sources(wrong_component_pin=True))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Missing, unsafe, or unpinned file: component.zip", result.stderr)
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
