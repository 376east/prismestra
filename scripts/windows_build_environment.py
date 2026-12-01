"""Select the pinned native Windows build environment for CI."""

import argparse
import os
from pathlib import Path
import subprocess

from build_openrgb_component import COMPONENT, REPO, read
from component_archive import check_amd64_executable, sha256
from components.build_hidapi import msvc_environment
from package_installer import read_prerequisite_lock, write_json


TARGET = "x86_64-pc-windows-msvc"
TARGET_ENV = "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC"
LINKER = f"{TARGET_ENV}_LINKER"
RUST_OVERRIDES = (
    "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTFLAGS",
    "CARGO_BUILD_RUSTC", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    "CARGO_BUILD_RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", f"{TARGET_ENV}_RUSTFLAGS",
    "RUSTDOC", "RUSTDOCFLAGS", "CARGO_BUILD_RUSTDOC", "CARGO_BUILD_RUSTDOCFLAGS",
    "CARGO_ENCODED_RUSTDOCFLAGS", f"{TARGET_ENV}_RUSTDOCFLAGS", f"{TARGET_ENV}_RUNNER",
)


def native_environment(vsdevcmd):
    pins = read(COMPONENT / "dependency-lock.json")["files"]["hidapi-hotplug.dll"]
    env = msvc_environment(vsdevcmd, pins)
    overrides = [key for key in RUST_OVERRIDES if key in env]
    if overrides:
        raise ValueError(f"Clear Rust environment overrides for the verified build: {', '.join(overrides)}")
    if (env.get("VSCMD_ARG_HOST_ARCH"), env.get("VSCMD_ARG_TGT_ARCH")) != ("x64", "x64"):
        raise ValueError("Expected native x64 Visual Studio build tools")
    linker = (Path(env["VCTOOLSINSTALLDIR"]) / "bin/Hostx64/x64/link.exe").resolve(strict=True)
    env[LINKER] = str(linker)
    return env


def build_receipt(env, commit, *, native_build_scope):
    rustc = subprocess.check_output(["rustc", "--version", "--verbose"], env=env, text=True).strip()
    version_fields = rustc.splitlines()
    if f"host: {TARGET}" not in version_fields:
        raise ValueError(f"Expected a native {TARGET} Rust toolchain")
    if env.get("GITHUB_ACTIONS") == "true":
        expected_release = env["RUSTUP_TOOLCHAIN"].removesuffix(f"-{TARGET}")
        if f"release: {expected_release}" not in version_fields:
            raise ValueError(f"Expected CI Rust {expected_release}; selected {version_fields[0]}")
    sdk_version = env["WINDOWSSDKVERSION"].rstrip("\\/")
    sdk = Path(env["WINDOWSSDKDIR"])
    linker = Path(env[LINKER])
    return {
        "commit": commit,
        "native_build_scope": native_build_scope,
        "runner": {"image": env.get("IMAGEOS"), "version": env.get("IMAGEVERSION")},
        "rustc": rustc,
        "cargo": subprocess.check_output(["cargo", "--version"], env=env, text=True).strip(),
        "cargo_lock_sha256": sha256(REPO / "Cargo.lock"),
        "msvc": {
            "toolset": env["VCTOOLSVERSION"].rstrip("\\/"),
            "linker": str(linker),
            "linker_sha256": sha256(linker),
        },
        "windows_sdk": {
            "version": sdk_version,
            "rc_sha256": sha256(sdk / "bin" / sdk_version / "x64/rc.exe"),
            "kernel32_lib_sha256": sha256(sdk / "Lib" / sdk_version / "um/x64/kernel32.lib"),
        },
    }


def select_vsdevcmd():
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    location = subprocess.check_output(
        [vswhere, "-latest", "-version", "[17.0,18.0)", "-products", "*",
         "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
         "-find", "Common7/Tools/VsDevCmd.bat"], text=True,
    ).strip()
    if not location:
        raise ValueError("Visual Studio 2022 x64 build tools were not found")
    return Path(location)


def build_app(env, target_dir):
    profile = "ci"
    subprocess.run(["cargo", "build", "--locked", "--profile", profile, "--target", TARGET,
                    "--target-dir", target_dir, "--bin", "pc-control-ui"], cwd=REPO, env=env, check=True)
    executable = target_dir / TARGET / profile / "pc-control-ui.exe"
    _, runtime_floor = read_prerequisite_lock(REPO / "scripts/installer/prerequisites.lock.json")
    with executable.open("rb") as stream:
        check_amd64_executable(stream, executable.name, runtime_floor)
    print(f"Verified Windows executable: {executable}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vsdevcmd", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--receipt", type=Path)
    mode.add_argument("--build-app", action="store_true")
    parser.add_argument("--target-dir", type=Path, default=REPO / "target")
    args = parser.parse_args()
    vsdevcmd = args.vsdevcmd or select_vsdevcmd()
    env = native_environment(vsdevcmd.resolve(strict=True))
    if args.build_app:
        build_app(env, args.target_dir.resolve())
        return
    receipt = build_receipt(env, os.environ["GITHUB_SHA"], native_build_scope=["app", "setup_policy_tools"])
    write_json(args.receipt, receipt)
    # Only export variables needed by the compiler, linker and SDK tools.
    keys = ("PATH", "INCLUDE", "LIB", "LIBPATH", "VCINSTALLDIR", "VCTOOLSINSTALLDIR",
            "VCTOOLSVERSION", "WINDOWSSDKDIR", "WINDOWSSDKVERSION", "UNIVERSALCRTSDKDIR",
            "UCRTVERSION", "VSCMD_ARG_HOST_ARCH", "VSCMD_ARG_TGT_ARCH", LINKER,
            "CL", "_CL_", "LINK", "_LINK_", "CFLAGS", "CXXFLAGS", "LDFLAGS")
    with Path(os.environ["GITHUB_ENV"]).open("a", encoding="utf-8") as stream:
        for key in keys:
            stream.write(f"{key}={env.get(key, '')}\n")


if __name__ == "__main__":
    main()
