"""Verify and reuse complete OpenRGB bundles from trusted Windows builds."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile

from build_openrgb_component import BUNDLE, CRT_FILES, REPO, verify_openrgb_gitlink
from component_archive import extract_component
from components.build_hidapi import msvc_environment
from components.package_openrgb_component import LICENSES, RECIPES, checked, hidapi_patch, read_json, safe_name
from components.verify_openrgb_component import MSVC_RUNTIME, REQUIRED, fingerprint, pe_imports, source_built_pawnio
from package_installer import read_prerequisite_lock


RECEIPT = "openrgb-cache.json"
READY = "openrgb-cache-ready"
SHA256 = re.compile(r"[0-9a-f]{64}")
KEY_PREFIX = "openrgb-windows-x64-v2-"
KEY = re.compile(KEY_PREFIX + r"[0-9a-f]{64}")


def build_input_pins(repo):
    component = "components/openrgb/"
    lock, _ = read_json(repo / component / "source-lock.json")
    assets, _ = read_json(repo / component / "distribution-assets.json")
    dependency_lock = repo / component / "dependency-lock.json"
    dependencies, _ = read_json(dependency_lock)
    overlay = hidapi_patch(dependency_lock, dependencies)
    # Include the recipes and notices shipped in the ZIP even if the build does not execute them.
    paths = [
        ".gitmodules",
        "scripts/build_openrgb_component.py",
        "scripts/pinned_setup_download.py",
        "scripts/component_archive.py",
        "scripts/openrgb_cache.py",
        "scripts/components/package_openrgb_component.py",
        "docs/openrgb-component-verification.md",
        *(f"scripts/components/{name}" for name in RECIPES),
        *(component + name for name in ("source-lock.json", "dependency-lock.json", "distribution-assets.json")),
        component + str(safe_name(lock["patch"])),
        *(component + str(safe_name(row["path"])) for row in assets["files"] if row["path"].startswith("licenses/")),
    ]
    if overlay is not None:
        paths.append(component + overlay.name)
    return {path: fingerprint(repo / path) for path in paths}


def cache_key(repo, image, toolchain, tools):
    if not image or not toolchain or not tools:
        raise ValueError("OpenRGB cache requires exact source, image and toolchain inputs")
    revision = verify_openrgb_gitlink(repo)
    _, runtime_floor = read_prerequisite_lock(repo / "scripts/installer/prerequisites.lock.json")
    selected_tools = {name: fingerprint(path) for name, path in tools.items()}
    data = json.dumps([revision, build_input_pins(repo), runtime_floor, image, toolchain, selected_tools],
                      sort_keys=True).encode("utf-8")
    return KEY_PREFIX + hashlib.sha256(data).hexdigest()


def hosted_cache_key(repo, env):
    image_os, image_version = env.get("ImageOS"), env.get("ImageVersion")
    if not image_os or not image_version or env.get("RUNNER_ARCH") != "X64":
        raise ValueError("Expected an exact hosted Windows x64 image")
    vsdevcmd = Path(env["VSDEVCMD"])
    lock, _ = read_json(repo / "components/openrgb/dependency-lock.json")
    selected = msvc_environment(vsdevcmd, lock["files"]["hidapi-hotplug.dll"])
    toolset = selected["VCTOOLSVERSION"]
    sdk_version = selected["WINDOWSSDKVERSION"]
    compiler = Path(selected["VCTOOLSINSTALLDIR"]) / "bin/Hostx64/x64"
    sdk = Path(selected["WINDOWSSDKDIR"]) / "bin" / sdk_version.rstrip("\\/") / "x64"
    cmake = vsdevcmd.parents[2] / "Common7/IDE/CommonExtensions/Microsoft/CMake"
    crt = Path(selected["VCTOOLSREDISTDIR"]) / "x64/Microsoft.VC143.CRT"
    git = shutil.which("git", path=env["PATH"])
    if git is None:
        raise ValueError("Git executable could not be established")
    tools = {
        "vsdevcmd": vsdevcmd, "git": Path(git),
        **{name: compiler / f"{name}.exe" for name in ("cl", "link", "lib")},
        **{name: sdk / f"{name}.exe" for name in ("rc", "mt")},
        "cmake": cmake / "CMake/bin/cmake.exe", "ninja": cmake / "Ninja/ninja.exe",
        **{Path(name).stem: crt / name for name in CRT_FILES},
        "7z": Path(env["ProgramFiles"]) / "7-Zip/7z.exe",
        "python": Path(sys.executable),
        "subst": Path(env["SystemRoot"]) / "System32/subst.exe",
    }
    return cache_key(repo, f"{image_os}/{image_version}", f"{toolset}/{sdk_version}", tools)


def verify_members(manifest, repo):
    component = repo / "components/openrgb"
    lock, _ = read_json(component / "source-lock.json")
    dependencies, _ = read_json(component / "dependency-lock.json")
    assets, _ = read_json(component / "distribution-assets.json")
    if (manifest["engine_revision"], manifest["engine_repository"]) != (lock["revision"], lock["repository"]):
        raise ValueError("Cached OpenRGB source differs from the checked source pin")
    expected = {
        **{f"build/{name}": fingerprint(component / name)
           for name in ("source-lock.json", "dependency-lock.json", lock["patch"])},
        **{f"build/{name}": fingerprint(repo / "scripts/components" / name) for name in RECIPES},
        "build/VERIFICATION.md": fingerprint(repo / "docs/openrgb-component-verification.md"),
        **{entry["path"]: {field: entry[field] for field in ("sha256", "size")}
           for entry in assets["files"] if entry["path"].partition("/")[0] in ("source", "licenses")},
    }
    overlay = hidapi_patch(component / "dependency-lock.json", dependencies)
    if overlay is not None:
        member = "build/" + overlay.name
        if member.casefold() in {path.casefold() for path in expected}:
            raise ValueError("HIDAPI patch collides with an existing build member")
        expected[member] = fingerprint(overlay)
    if not {f"licenses/{name}" for name in LICENSES} <= expected.keys():
        raise ValueError("Missing OpenRGB notices in the checked distribution pins")
    required = {f"runtime/{name}" for name in REQUIRED} | expected.keys()
    allowed = required | {f"runtime/{name}" for name in MSVC_RUNTIME}
    entries = {row["path"]: row for row in manifest["files"]}
    if not required <= entries.keys() <= allowed:
        raise ValueError("Cached OpenRGB bundle is incomplete or has unexpected members")
    for path, pin in expected.items():
        if any(entries[path][field] != value for field, value in pin.items()):
            raise ValueError(f"Cached OpenRGB member differs from the checked input: {path}")
    for name, pin in dependencies["files"].items():
        if not source_built_pawnio(name, pin) and entries[f"runtime/{name}"]["sha256"] != pin["sha256"]:
            raise ValueError(f"Cached OpenRGB dependency differs from the checked pin: {name}")


def restore(cache, key, work, repo=REPO):
    checked(cache, directory=True)
    if {path.name for path in cache.iterdir()} != {BUNDLE, RECEIPT}:
        raise ValueError("Unexpected contents of the OpenRGB cache")
    receipt_path = checked(cache / RECEIPT)
    if receipt_path.stat().st_size > 4096:
        raise ValueError("Unexpected OpenRGB cache receipt size")
    receipt, _ = read_json(receipt_path)
    digest = receipt["bundle_sha256"]
    if receipt["key"] != key or not SHA256.fullmatch(digest):
        raise ValueError("Cached OpenRGB receipt does not match the exact build key")
    bundle = checked(cache / BUNDLE)
    _, runtime_floor = read_prerequisite_lock(repo / "scripts/installer/prerequisites.lock.json")
    with tempfile.TemporaryDirectory(dir=work, prefix="validate-openrgb-") as scratch:
        staged = Path(scratch) / "component"
        # Verify ZIP layout, every member's digest and the AMD64 linker/runtime floor.
        extract_component(bundle, staged, digest, runtime_floor)
        manifest, _ = read_json(staged / "component-manifest.json")
        verify_members(manifest, repo)
        pawnio = "PawnIOLib.dll"
        dependencies, _ = read_json(repo / "components/openrgb/dependency-lock.json")
        if source_built_pawnio(pawnio, dependencies["files"].get(pawnio, {})):
            pe_imports((staged / "runtime" / pawnio).read_bytes(), require_pawnio_exports=True)
    return bundle


def save(cache, key, bundle):
    checked(cache.parent, directory=True)
    cache.mkdir()
    shutil.copyfile(bundle, cache / BUNDLE)
    receipt = {"key": key, "bundle_sha256": fingerprint(bundle)["sha256"]}
    (cache / RECEIPT).write_text(json.dumps(receipt) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github-actions", action="store_true")
    parser.add_argument("--image")
    parser.add_argument("--toolchain")
    parser.add_argument("--tool", nargs=2, action="append", metavar=("NAME", "PATH"))
    args = parser.parse_args()
    if args.github_actions:
        key = hosted_cache_key(REPO, os.environ)
        with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as stream:
            stream.write(f"key={key}\n")
        return
    if not (args.image and args.toolchain and args.tool):
        parser.error("Provide --image, --toolchain and --tool, or use --github-actions.")
    print(cache_key(REPO, args.image, args.toolchain,
                    {name: Path(path) for name, path in args.tool}))


if __name__ == "__main__":
    main()
