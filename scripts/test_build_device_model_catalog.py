"""Check which OpenRGB patches can reuse the catalog from pinned source."""

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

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


if __name__ == "__main__":
    unittest.main()
