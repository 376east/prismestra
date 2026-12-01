"""Verify Windows release payloads and optionally unpack an exactly pinned archive."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import tempfile
import zipfile

from component_archive import json_object, sha256


VERSION = r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){3}"
SHA256 = r"[0-9a-f]{64}"
SUMS = "SHA256SUMS.txt"
RECEIPT = "build-receipt.json"
LIGHT_MANIFEST = "install-manifest.json"
OFFLINE_MANIFEST = "offline-install-manifest.json"


def installer_version(value):
    if not isinstance(value, str) or not re.fullmatch(VERSION, value) or any(
        int(part) > 65535 for part in value.split(".")
    ):
        raise ValueError("Invalid installer version.")
    return value


def payload_names(version):
    return (f"Prismestra-Setup-{version}-x64.exe", f"Prismestra-Setup-Offline-{version}-x64.exe",
            f"Prismestra-Sources-{version}.zip", LIGHT_MANIFEST, OFFLINE_MANIFEST)


def unpack(root, archive, artifact_hash, version):
    expected = {*payload_names(version), SUMS, RECEIPT}
    # Verify a private snapshot so the bytes unpacked stay bound to the digest.
    with archive.open("rb") as source, tempfile.TemporaryFile(dir=root.parent) as stream:
        digest = hashlib.sha256()
        for chunk in iter(lambda: source.read(1 << 20), b""):
            digest.update(chunk)
            stream.write(chunk)
        if digest.hexdigest() != artifact_hash:
            raise ValueError("Candidate artifact ZIP SHA-256 differs from the pin.")
        stream.seek(0)
        with zipfile.ZipFile(stream) as package:
            members = package.infolist()
            if len(members) != len(expected) or {member.filename for member in members} != expected:
                raise ValueError("Unexpected files in the candidate artifact ZIP for the pinned installer version.")
            if any(root.iterdir()):
                raise ValueError("Candidate extraction requires an empty directory.")
            for member in members:
                with package.open(member) as source, (root / member.filename).open("xb") as destination:
                    shutil.copyfileobj(source, destination)


def verify(root, commit, sums_hash, version=None):
    sums = root / SUMS
    with sums.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != sums_hash:
            raise ValueError("Checksum list differs from the build output.")
        stream.seek(0)
        lines = stream.read().decode("utf-8").splitlines()
    light = json_object((root / LIGHT_MANIFEST).read_bytes())
    if (light.get("product"), light.get("commit"), light.get("data_namespace")) != ("Prismestra", commit, None):
        raise ValueError("Expected the production installer manifest for this commit.")
    actual_version = installer_version(light.get("installer_version"))
    if version is not None and actual_version != version:
        raise ValueError("Candidate installer version differs from the explicit pin.")
    setup, offline_setup, sources, *_ = names = payload_names(actual_version)
    entries = tuple(root.iterdir())
    if ({path.name for path in entries} != {*names, SUMS, RECEIPT}
            or any(path.is_symlink() or not path.is_file() for path in entries)):
        raise ValueError("Unexpected candidate files.")
    hashes = {}
    for line in lines:
        entry = re.fullmatch(rf"({SHA256})  ([a-zA-Z0-9._-]+)", line)
        if not entry:
            raise ValueError("Invalid checksum entry.")
        digest, name = entry.groups()
        if name not in names or name in hashes:
            raise ValueError(f"Unexpected checksum entry: {name}")
        if sha256(root / name) != digest:
            raise ValueError(f"File SHA-256 mismatch: {name}")
        hashes[name] = digest
    if len(hashes) != len(names):
        raise ValueError("Candidate is missing file checksums.")
    offline = json_object((root / OFFLINE_MANIFEST).read_bytes())
    app_hash, backend_hash = light["app_sha256"], light["backend"]["sha256"]
    if (not all(isinstance(value, str) and re.fullmatch(SHA256, value) for value in (app_hash, backend_hash))
            or (offline.get("product"), offline.get("commit"), offline.get("installer_version"),
                offline.get("data_namespace"), offline["app_sha256"], offline["backend"]["sha256"])
            != ("Prismestra", commit, actual_version, None, app_hash, backend_hash)
            or light["prerequisites"].get("webview2_bootstrapper") is None
            or light["prerequisites"].get("webview2_x64") is not None
            or offline["prerequisites"].get("webview2_x64") is None
            or offline["prerequisites"].get("webview2_bootstrapper") is not None):
        raise ValueError("Expected two installer variants for the same Prismestra payload.")
    with (root / RECEIPT).open("rb") as stream:
        receipt_bytes = stream.read((64 << 10) + 1)
    if len(receipt_bytes) > 64 << 10:
        raise ValueError("Build receipt exceeds the expected input size.")
    receipt = json_object(receipt_bytes)
    executables = receipt.get("executables_sha256")
    manifests = receipt.get("install_manifests_sha256")
    if not isinstance(executables, dict) or not isinstance(manifests, dict):
        raise ValueError("Expected the Windows build receipt and payload digest maps.")
    for key, actual, expected in (
        ("commit", receipt.get("commit"), commit),
        ("installer_version", receipt.get("installer_version"), actual_version),
        ("sums_sha256", receipt.get("sums_sha256"), sums_hash),
        ("Prismestra.exe", executables.get("Prismestra.exe"), app_hash),
        *((name, executables.get(name), hashes[name]) for name in (setup, offline_setup)),
        *((name, manifests.get(name), hashes[name]) for name in (LIGHT_MANIFEST, OFFLINE_MANIFEST)),
        ("sources_sha256", receipt.get("sources_sha256"), hashes[sources]),
    ):
        if actual != expected:
            raise ValueError(f"Build receipt differs from the candidate ({key}).")
    msvc, sdk, inno, backend = (receipt.get(name) for name in ("msvc", "windows_sdk", "inno", "openrgb"))
    if not all(isinstance(row, dict) for row in (msvc, sdk, inno, backend)):
        raise ValueError("The build receipt is missing native Windows toolchain evidence.")
    fields = (
        (receipt.get("cargo_lock_sha256"), SHA256), (msvc.get("linker_sha256"), SHA256),
        (sdk.get("rc_sha256"), SHA256), (sdk.get("kernel32_lib_sha256"), SHA256),
        (inno.get("bootstrap_sha256"), SHA256), (inno.get("iscc_sha256"), SHA256),
        (backend.get("bundle_sha256"), SHA256), (receipt.get("rustc"), r"[\s\S]*"),
        (receipt.get("cargo"), r"cargo [0-9][\s\S]*"), (msvc.get("toolset"), r"[0-9]+(?:\.[0-9]+){2}"),
        (sdk.get("version"), r"[0-9]+(?:\.[0-9]+){3}"), (inno.get("pinned_version"), r"[0-9]+(?:\.[0-9]+){2}"),
    )
    if (not all(isinstance(value, str) and re.fullmatch(pattern, value) for value, pattern in fields)
            or "host: x86_64-pc-windows-msvc" not in receipt["rustc"].splitlines()):
        raise ValueError("The build receipt is missing native Windows toolchain evidence.")
    return {
        "BuildReceiptSha256": hashlib.sha256(receipt_bytes).hexdigest(),
        "InstallerVersion": actual_version, "AppSha256": app_hash, "BackendSha256": backend_hash,
        "OfflineSetup": str(root / offline_setup), "OfflineSetupSha256": hashes[offline_setup],
        "OfflineManifestSha256": hashes[OFFLINE_MANIFEST], "Setup": str(root / setup),
        "SetupSha256": hashes[setup], "ManifestSha256": hashes[LIGHT_MANIFEST], "SourcesSha256": hashes[sources],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--sums-sha256", required=True)
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--artifact-sha256")
    parser.add_argument("--installer-version")
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit) or not re.fullmatch(SHA256, args.sums_sha256):
        parser.error("Expected the exact commit and checksum-list digest.")
    if len([value for value in (args.archive, args.artifact_sha256, args.installer_version) if value is not None]) not in (0, 3):
        parser.error("Archive extraction requires --archive, --artifact-sha256 and --installer-version.")
    try:
        root = args.directory.resolve(strict=True)
        version = None
        if args.archive is not None:
            version = installer_version(args.installer_version)
            if not re.fullmatch(SHA256, args.artifact_sha256):
                raise ValueError("Expected the exact candidate archive digest.")
            unpack(root, args.archive, args.artifact_sha256, version)
        print(json.dumps(verify(root, args.commit, args.sums_sha256, version)))
    except (OSError, ValueError, KeyError, TypeError, zipfile.BadZipFile) as error:
        parser.exit(1, f"Candidate verification: {error}\n")


if __name__ == "__main__":
    main()
