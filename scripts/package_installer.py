"""Stage hash-pinned inputs and build Prismestra-Setup-<version>-x64.exe."""

import argparse
from functools import cache
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit
import zipfile

from component_archive import check_amd64_executable, extract_component, file_pin, json_object, safe_archive_name, sha256
from components.verify_openrgb_component import pe_imports


ROOT = Path(__file__).resolve().parent
APP_ID = "9bb22971-3e88-434d-b212-ab8cf717799a"
WEBVIEW_PROBE = "Prismestra-Setup-Probe.exe"
WEBVIEW_PROBE_IMPORTS = {
    "advapi32.dll", "api-ms-win-core-synch-l1-2-0.dll", "kernel32.dll", "ntdll.dll",
}
POLICY_TOOL = "Prismestra-Setup-Policy.exe"
UPDATE_TARGET = "Prismestra-Update-Target.json"
LEGACY_STARTUP_TOOL = "Prismestra-Legacy-Startup.exe"
POLICY_TOOL_IMPORTS = WEBVIEW_PROBE_IMPORTS | {
    "bcryptprimitives.dll", "combase.dll", "ole32.dll", "oleaut32.dll", "shell32.dll",
}
LEGACY_STARTUP_TOOL_IMPORTS = POLICY_TOOL_IMPORTS | {"user32.dll"}
PREREQUISITES = {
    "vc_redist_x64": ("vc_redist.x64.exe", 10 << 20, "Microsoft Corporation", {"aka.ms", "download.visualstudio.microsoft.com"}),
    "webview2_x64": ("MicrosoftEdgeWebView2RuntimeInstallerX64.exe", 30 << 20, "Microsoft Corporation", {"go.microsoft.com", "msedge.sf.dl.delivery.mp.microsoft.com", "msedge.api.cdp.microsoft.com"}),
    "webview2_bootstrapper": ("MicrosoftEdgeWebview2Setup.exe", 1 << 20, "Microsoft Corporation",
                              {"msedge.sf.dl.delivery.mp.microsoft.com", "msedge.api.cdp.microsoft.com"}),
    "pawnio": ("PawnIO_setup.exe", 1 << 16, "namazso.eu", {"pawnio.eu", "github.com"}),
}


def write_json(path, data):
    path.write_bytes((json.dumps(data, sort_keys=True, indent=2, ensure_ascii=False) + "\n").encode())


def authenticode(path, publisher):
    if sys.platform != "win32":
        raise ValueError("Prerequisite Authenticode verification requires Windows")
    env = dict(os.environ, PRISMESTRA_PACKAGE_SIGNATURE_FILE=str(path))
    powershell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    env["PSMODULEPATH"] = str(powershell.parent / "Modules")
    result = subprocess.run(
        [str(powershell), "-NoProfile", "-NonInteractive", "-Command",
         "$s=Get-AuthenticodeSignature -LiteralPath $env:PRISMESTRA_PACKAGE_SIGNATURE_FILE; "
         "if ($s.Status -ne 'Valid') { exit 1 }; "
         "$s.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName,$false)"],
        env=env, text=True, capture_output=True,
    )
    if result.returncode:
        raise ValueError(f"Authenticode validation failed for {path.name}: {result.stderr.strip()}")
    signature = result.stdout.strip()
    if signature.casefold() != publisher.casefold():
        raise ValueError(f"Unexpected prerequisite publisher for {path.name}: {signature}")


def read_prerequisite_lock(lock_path):
    lock = json_object(lock_path.read_bytes())
    packages = lock["packages"]
    if (lock["version"] != 1 or lock["architecture"] != "x64" or not isinstance(packages, dict)
            or not {"vc_redist_x64", "webview2_x64"} <= packages.keys()
            or not packages.keys() <= PREREQUISITES.keys()):
        raise ValueError("The prerequisite lock must pin x64 VC and WebView2 standalone installers")
    floor = parse_vc_version(lock.get("minimum_vc_runtime"), "minimum_vc_runtime")
    vc = packages["vc_redist_x64"]
    bundled = parse_vc_version(vc.get("version") if isinstance(vc, dict) else None, "bundled VC installer version")
    if floor > bundled:
        raise ValueError("minimum_vc_runtime exceeds the bundled VC installer version")
    return packages, floor


def parse_vc_version(value, label):
    if not isinstance(value, str) or not re.fullmatch(r"14(?:\.[0-9]{1,5}){3}", value):
        raise ValueError(f"{label} must be a four-part VC 14 runtime version")
    parts = tuple(map(int, value.split(".")))
    if any(part > 65535 for part in parts):
        raise ValueError(f"{label} contains a component above 65535")
    return parts


def stage_prerequisites(packages, source, destination):
    destination.mkdir()
    for key, package in sorted(packages.items()):
        filename, min_size, publisher, hosts = PREREQUISITES[key]
        if set(package) != {"file", "size", "sha256", "publisher", "source", "version"}:
            raise ValueError(f"Unexpected prerequisite lock fields for {key}")
        url = urlsplit(package["source"])
        if (package["file"] != filename
                or package["publisher"].casefold() != publisher.casefold()
                or url.scheme != "https" or url.netloc not in hosts
                or (key == "pawnio" and url.netloc == "github.com"
                    and not url.path.startswith("/namazso/PawnIO.Setup/releases/download/"))
                or not re.fullmatch(r"\d+\.\d+\.\d+(?:\.\d+)?", package["version"])
                or type(package["size"]) is not int or not min_size <= package["size"] <= 512 << 20):
            raise ValueError(f"Invalid prerequisite pin: {key}")
        pinned = source / filename
        file_pin(pinned, package["sha256"])
        if pinned.stat().st_size != package["size"]:
            raise ValueError(f"Prerequisite size mismatch: {filename}")
        staged = destination / filename
        shutil.copyfile(pinned, staged)
        file_pin(staged, package["sha256"])
        authenticode(staged, publisher)


def stage_app_notices(release_dir, payload, app_sha, commit):
    release = json_object((release_dir / "release-manifest.json").read_bytes())
    if (release["product"], release["commit"], release["executable_sha256"]) != ("Prismestra", commit, app_sha):
        raise ValueError("Application notices do not belong to the pinned release")
    source_name = safe_archive_name(release["source_archive"])
    if len(source_name.parts) != 1:
        raise ValueError("Expected a source archive filename in the release manifest")
    license_path = release_dir / "LICENSE"
    if license_path.is_symlink() or not license_path.is_file():
        raise ValueError("Missing application LICENSE")
    shutil.copyfile(license_path, payload / "LICENSE")
    notices = release_dir / "licenses"
    if notices.is_symlink() or not notices.is_dir():
        raise ValueError("Missing application license notices")
    for source in sorted(notices.rglob("*")):
        if source.is_symlink() or not (source.is_file() or source.is_dir()):
            raise ValueError("Unsafe release notice path")
        if source.is_file():
            target = payload / "licenses" / source.relative_to(notices)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
    if not (payload / "licenses").is_dir():
        raise ValueError("Empty release license notices")
    return source_name.as_posix()


def stage_webview_probe(destination):
    probe = destination / WEBVIEW_PROBE
    linker = os.environ.get("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER")
    linker_args = ["-C", f"linker={linker}"] if linker else []
    subprocess.run([
        "rustc", "--edition", "2024", "--target", "x86_64-pc-windows-msvc",
        "-C", "target-feature=+crt-static", "-C", "opt-level=s", *linker_args,
        "--crate-name", "prismestra_setup_probe", "-o", str(probe),
        str(ROOT / "installer/webview-probe.rs"),
    ], check=True)
    with probe.open("rb") as image:
        check_amd64_executable(image, WEBVIEW_PROBE, require_gui=True)
    imports = pe_imports(probe.read_bytes())
    if not imports["normal"] or imports["delay"] or set(imports["normal"]) - WEBVIEW_PROBE_IMPORTS:
        raise ValueError(f"Setup WebView2 probe must use only inbox Windows libraries: {imports}")
    return sha256(probe)


def stage_setup_tools(destination):
    target = "x86_64-pc-windows-msvc"
    hashes = {}
    with tempfile.TemporaryDirectory(prefix="prismestra-setup-tools-") as build:
        subprocess.run([
            "cargo", "build", "--locked", "--release", "--bins", "--target", target,
            "--manifest-path", str(ROOT / "installer/policy-tool/Cargo.toml"),
            "--target-dir", build,
        ], check=True, env={**os.environ, "CARGO_ENCODED_RUSTFLAGS": "-C\x1ftarget-feature=+crt-static"})
        for binary, installed_name, allowed_imports in (
            ("prismestra-setup-policy.exe", POLICY_TOOL, POLICY_TOOL_IMPORTS),
            ("prismestra-legacy-startup.exe", LEGACY_STARTUP_TOOL, LEGACY_STARTUP_TOOL_IMPORTS),
        ):
            source = Path(build) / target / "release" / binary
            with source.open("rb") as image:
                check_amd64_executable(image, installed_name, require_gui=True)
            imports = pe_imports(source.read_bytes())
            if not imports["normal"] or imports["delay"] or set(imports["normal"]) - allowed_imports:
                raise ValueError(f"{installed_name} must use only inbox Windows libraries: {imports}")
            tool = destination / installed_name
            shutil.copyfile(source, tool)
            hashes[installed_name] = sha256(tool)
    return hashes


def stage_inno_source(stage, version, stem, *, test_namespace, webview_probe_hash,
                      setup_tool_hashes, include_pawnio, runtime_floor, light=False,
                      update_target_hash=None):
    app_name = "Prismestra Lifecycle Test" if test_namespace else "Prismestra"
    app_dir = f"{app_name}\\{test_namespace}" if test_namespace else app_name
    compiler_defs = [
        ("ProductName", app_name), ("ProductDirectory", app_dir),
        ("InstallerVersion", version), ("InstallerBaseName", stem),
        ("InstallerAppId", test_namespace or APP_ID),
        ("ShortcutName", f"{app_name} {test_namespace}" if test_namespace else app_name),
        ("StartupValue", f"Prismestra-Test-{test_namespace}" if test_namespace else "Prismestra"),
    ]
    defs = [f'#define {name} "{value}"' for name, value in compiler_defs]
    if test_namespace:
        defs.append("#define LifecycleTest")
    else:
        defs.append(f'#define WebViewProbeSha256 "{webview_probe_hash}"')
        defs.append(f'#define PolicyToolSha256 "{setup_tool_hashes[POLICY_TOOL]}"')
        defs.append(f'#define LegacyStartupToolSha256 "{setup_tool_hashes[LEGACY_STARTUP_TOOL]}"')
        defs.append(f'#define UpdateTargetSha256 "{update_target_hash}"')
    if light:
        defs.append("#define DownloadWebView")
    if include_pawnio:
        defs.append("#define IncludePawnIO")
    if runtime_floor is not None:
        for name, part in zip(("VcMajor", "VcMinor", "VcBuild", "VcRevision"), runtime_floor):
            defs.append(f"#define {name} {part}")
    (stage / "generated.iss").write_bytes(("\n".join(defs) + "\n").encode("utf-8"))
    for name in ("Prismestra.iss", "guard-native.iss"):
        shutil.copyfile(ROOT / "installer" / name, stage / name)


def package(args, *, shared_helpers=None):
    if not re.fullmatch(r"[0-9a-f]{40}", args.expected_commit):
        raise ValueError("Use a full lowercase Git commit SHA")
    if not re.fullmatch(r"\d{1,5}\.\d{1,5}\.\d{1,5}(?:\.\d{1,5})?", args.version):
        raise ValueError("Use a numeric installer version, such as 0.1.0.5")
    if any(int(part) > 65535 for part in args.version.split(".")):
        raise ValueError("Installer version components must fit in a 16-bit number")
    test_mode = args.test_namespace is not None
    light = args.lightweight
    if test_mode:
        if not re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", args.test_namespace):
            raise ValueError("Use a lowercase GUID for the isolated test namespace")
        if args.test_namespace == APP_ID:
            raise ValueError("Test namespace must differ from the production AppId")
        if args.prerequisite_lock or args.prerequisite_dir or light:
            raise ValueError("Lifecycle fixtures cannot contain prerequisites or drivers")
    elif not all((args.prerequisite_lock, args.prerequisite_dir, args.release_dir)):
        raise ValueError("Production requires the prerequisite lock, its files and the release notices")
    if not args.stage_only and not args.iscc:
        raise ValueError("Provide --iscc or choose --stage-only")
    packages, runtime_floor = ({}, None) if test_mode else read_prerequisite_lock(args.prerequisite_lock)
    packages = dict(packages)
    if light:
        if "webview2_bootstrapper" not in packages:
            raise ValueError("Light Setup requires a pinned WebView2 bootstrapper")
        del packages["webview2_x64"]
    else:
        packages.pop("webview2_bootstrapper", None)
    file_pin(args.app_exe, args.app_sha256)
    with args.app_exe.open("rb") as image:
        check_amd64_executable(image, "Prismestra.exe", runtime_floor)

    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    stage = output / "stage"
    payload = stage / "payload"
    payload.mkdir(parents=True)
    backend = extract_component(
        args.component_zip, payload / "components/openrgb", args.component_sha256, runtime_floor
    )
    app = payload / "Prismestra.exe"
    shutil.copyfile(args.app_exe, app)
    file_pin(app, args.app_sha256)
    release_source = stage_app_notices(args.release_dir, payload, args.app_sha256, args.expected_commit) if args.release_dir else None
    webview_probe_hash = None
    setup_tool_hashes = {}
    if not test_mode:
        prerequisites = stage / "prerequisites"
        stage_prerequisites(packages, args.prerequisite_dir, prerequisites)
        if shared_helpers is None:
            webview_probe_hash = stage_webview_probe(prerequisites)
            setup_tool_hashes = stage_setup_tools(payload)
        else:
            source, webview_probe_hash, setup_tool_hashes = shared_helpers()
            for name, digest in {**setup_tool_hashes, WEBVIEW_PROBE: webview_probe_hash}.items():
                destination = (prerequisites if name == WEBVIEW_PROBE else payload) / name
                shutil.copyfile(source / name, destination)
                file_pin(destination, digest)
    manifest = {
        "version": 1, "product": "Prismestra", "commit": args.expected_commit,
        "app_sha256": args.app_sha256, "app_release_source": release_source,
        "backend": backend, "prerequisites": packages,
        "installer_version": args.version, "data_namespace": args.test_namespace,
    }
    if runtime_floor is not None:
        manifest["minimum_vc_runtime"] = ".".join(map(str, runtime_floor))
    write_json(payload / "install-manifest.json", manifest)
    update_target_hash = None
    if not test_mode:
        component_manifest = payload / "components/openrgb/component-manifest.json"
        runtime = json_object(component_manifest.read_bytes())["files"]
        update_target = stage / "prerequisites" / UPDATE_TARGET
        write_json(update_target, {
            "install_manifest_sha256": sha256(payload / "install-manifest.json"),
            "component_manifest_sha256": sha256(component_manifest),
            "app_sha256": args.app_sha256,
            "policy_tool_sha256": setup_tool_hashes[POLICY_TOOL],
            "legacy_startup_sha256": setup_tool_hashes[LEGACY_STARTUP_TOOL],
            "runtime_sha256": {
                row["path"].removeprefix("runtime/"): row["sha256"]
                for row in runtime if row["path"].startswith("runtime/")
            },
        })
        update_target_hash = sha256(update_target)
    if test_mode:
        stem = f"Prismestra-{args.version}-{args.expected_commit[:12]}-x64-test-{args.test_namespace}"
    else:
        variant = "" if light else "-Offline"
        stem = f"Prismestra-Setup{variant}-{args.version}-x64"
    stage_inno_source(stage, args.version, stem, test_namespace=args.test_namespace,
                      webview_probe_hash=webview_probe_hash, setup_tool_hashes=setup_tool_hashes,
                      include_pawnio="pawnio" in packages, runtime_floor=runtime_floor, light=light,
                      update_target_hash=update_target_hash)

    receipt = {"scope": "staged_only", "manifest_sha256": sha256(payload / "install-manifest.json")}
    if webview_probe_hash is not None:
        receipt["webview_probe_sha256"] = webview_probe_hash
    if not args.stage_only:
        iscc = args.iscc.resolve(strict=True)
        subprocess.run([str(iscc), "/Qp", str(stage / "Prismestra.iss")], cwd=stage, check=True)
        installer = stage / "dist" / (stem + ".exe")
        if not installer.is_file():
            raise ValueError("Inno Setup did not produce the expected single installer")
        receipt.update(scope="compiled_only", installer=installer.relative_to(output).as_posix(),
                       installer_sha256=sha256(installer), installer_bytes=installer.stat().st_size)
    write_json(output / "installer-receipt.json", receipt)
    return receipt


def package_both(args, offline_output):
    with tempfile.TemporaryDirectory(prefix="prismestra-setup-helpers-") as directory:
        source = Path(directory)

        @cache
        def build_helpers():
            return source, stage_webview_probe(source), stage_setup_tools(source)

        light = package(args, shared_helpers=build_helpers)
        offline = argparse.Namespace(**vars(args))
        offline.output = offline_output
        offline.lightweight = False
        return {"light": light, "offline": package(offline, shared_helpers=build_helpers)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("app-exe", "component-zip", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    for name in ("app-sha256", "component-sha256", "expected-commit", "version"):
        parser.add_argument("--" + name, required=True)
    for name in ("release-dir", "prerequisite-lock", "prerequisite-dir", "iscc"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--test-namespace", "--data-namespace", dest="test_namespace")
    parser.add_argument("--lightweight", action="store_true")
    parser.add_argument("--offline-output", type=Path,
                        help="also build Offline Setup alongside --lightweight, sharing native helper builds")
    parser.add_argument("--stage-only", action="store_true")
    args = parser.parse_args()
    if args.offline_output is not None:
        if not args.lightweight or args.test_namespace or args.output.resolve() == args.offline_output.resolve():
            parser.error("--offline-output requires --lightweight, production inputs and a distinct output directory")
    try:
        result = package(args) if args.offline_output is None else package_both(args, args.offline_output)
        print(json.dumps(result, sort_keys=True))
    except (KeyError, OSError, TypeError, ValueError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        parser.exit(1, f"Installer packaging: {error}\n")


if __name__ == "__main__":
    main()
