"""Check production and namespaced lifecycle Inno sources with ISCC output disabled."""

import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time

from build_windows_candidate import INNO_INPUT, INSTALLER, install_inno
from package_installer import (
    LEGACY_STARTUP_TOOL, POLICY_TOOL, UPDATE_TARGET, WEBVIEW_PROBE, read_prerequisite_lock, stage_inno_source,
)
from pinned_setup_download import fetch


def check_source(iscc, stage, variant):
    print(f"Checking {variant} Inno source", flush=True)
    started = time.monotonic()
    subprocess.run([iscc, "/O-", "/Qp", stage / "Prismestra.iss"], cwd=stage, check=True)
    print(f"{variant} Inno source check passed in {time.monotonic() - started:.2f} s", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--iscc", type=Path, help="Reuse a local copy of the pinned compiler")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="prismestra-inno-check-") as directory:
        root = Path(directory)
        if args.iscc is None:
            started = time.monotonic()
            bootstrap = fetch(root, "inno-bootstrap.exe", *INNO_INPUT)
            iscc = install_inno(root, bootstrap)
            print(f"Pinned ISCC ready in {time.monotonic() - started:.2f} s", flush=True)
        else:
            iscc = args.iscc.resolve(strict=True)

        stage = root / "source"
        prereqs = stage / "prerequisites"
        prereqs.mkdir(parents=True)
        packages, runtime_floor = read_prerequisite_lock(INSTALLER / "prerequisites.lock.json")
        # /O- still checks [Files] paths. Empty placeholders suffice for syntax checking.
        for name in (WEBVIEW_PROBE, UPDATE_TARGET, *(pin["file"] for pin in packages.values())):
            (prereqs / name).touch()
        payload = stage / "payload"
        payload.mkdir()
        (payload / "placeholder.txt").touch()
        (payload / POLICY_TOOL).touch()
        fake_hash = "0" * 64
        version = "0.0.0.1"
        stage_inno_source(
            stage, version, "SyntaxCheck", test_namespace=None, webview_probe_hash=fake_hash,
            setup_tool_hashes={POLICY_TOOL: fake_hash, LEGACY_STARTUP_TOOL: fake_hash},
            include_pawnio="pawnio" in packages, runtime_floor=runtime_floor,
            update_target_hash=fake_hash,
        )
        check_source(iscc, stage, "Production")

        stage = root / "lifecycle-source"
        payload = stage / "payload"
        payload.mkdir(parents=True)
        (payload / "Prismestra.exe").touch()
        namespace = "ac281a3e-0afa-44c7-8f3f-79e4d0f5a8a2"
        stem = f"Prismestra-{version}-{fake_hash[:12]}-x64-test-{namespace}"
        stage_inno_source(
            stage, version, stem, test_namespace=namespace, webview_probe_hash=None,
            setup_tool_hashes={}, include_pawnio=False, runtime_floor=None, light=False,
        )
        check_source(iscc, stage, "Namespaced lifecycle")


if __name__ == "__main__":
    main()
