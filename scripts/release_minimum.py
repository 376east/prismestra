"""Record evidence for historical Stable installation fixtures."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
from tempfile import TemporaryDirectory

from component_archive import json_object
from verify_candidate import RECEIPT, SHA256, installer_version, verify


INSTALLER = Path(__file__).resolve().parent / "installer"


def baseline():
    return json_object((INSTALLER / "stable-upgrade-baseline.lock.json").read_bytes())


def read_report(path, commit, version, setup_hash, manifest_hash):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode)
            or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
        raise ValueError("Expected a small regular scenario report.")
    with path.open("rb") as stream:
        data = stream.read((64 << 10) + 1)
    if len(data) > 64 << 10:
        raise ValueError("Expected a small regular scenario report.")
    report = json_object(data.removeprefix(b"\xef\xbb\xbf"))
    fields = ("commit", "installer_version", "installer_sha256", "manifest_sha256")
    if tuple(report.get(key) for key in fields) != (commit, version, setup_hash, manifest_hash):
        raise ValueError(f"Scenario report does not describe the exact tested installer: {path.name}.")
    return report, hashlib.sha256(data).hexdigest()


def record(directory, commit, sums, light_path, offline_path, upgrade_path):
    candidate = verify(directory, commit, sums)
    pin = baseline()
    version = candidate["InstallerVersion"]
    baseline_version = installer_version(pin["version"])
    if not version.endswith(".0") or tuple(map(int, version.split("."))) <= tuple(map(int, baseline_version.split("."))):
        raise ValueError("The release candidate must be a .0 installer newer than the upgrade baseline.")
    light = read_report(light_path, commit, version, candidate["SetupSha256"], candidate["ManifestSha256"])
    offline = read_report(offline_path, commit, version,
                          candidate["OfflineSetupSha256"], candidate["OfflineManifestSha256"])
    upgrade = read_report(upgrade_path, commit, version, candidate["SetupSha256"], candidate["ManifestSha256"])
    for launch, _ in (light, offline):
        first_run = launch.get("first_run")
        if (launch.get("standard_user") is not True or launch.get("automatic_setup") is not True
                or not isinstance(first_run, dict) or first_run.get("native_outputs") is not True
                or first_run.get("phase") not in ("applied", "discovered", "complete")
                or launch.get("resident_shell") != "process_drained_by_shutdown"):
            raise ValueError("Expected an installed standard-user process to initialize, discover and drain.")
    observed, upgrade_hash = upgrade
    previous, before, after = (observed.get(key) for key in ("previous", "saved_data_before", "saved_data_after"))
    if ((observed.get("scope"), observed.get("result")) != ("release_minimum_upgrade", "passed")
            or observed.get("upgrade_verified") is not True
            or not all(isinstance(item, dict) for item in (previous, before, after))
            or previous.get("installer_sha256") != pin["sha256"]):
        raise ValueError("Expected a completed upgrade from the pinned Stable Setup.")
    for name in ("profile.json", "state/lighting-local.json"):
        digest = before.get(name)
        if not isinstance(digest, str) or not re.fullmatch(SHA256, digest) or after.get(name) != digest:
            raise ValueError(f"The upgrade did not preserve {name}.")
    path = directory / RECEIPT
    with path.open("rb") as stream:
        data = stream.read((64 << 10) + 1)
    if hashlib.sha256(data).hexdigest() != candidate["BuildReceiptSha256"]:
        raise ValueError("Build receipt changed after candidate verification.")
    receipt = json_object(data)
    if "release_minimum" in receipt:
        raise ValueError("The candidate already has release acceptance evidence.")
    receipt["release_minimum"] = {
        "commit": commit, "installer_version": version, "baseline_setup_sha256": pin["sha256"],
        "setup_sha256": candidate["SetupSha256"], "offline_setup_sha256": candidate["OfflineSetupSha256"],
        "sources_sha256": candidate["SourcesSha256"], "light_report_sha256": light[1],
        "offline_report_sha256": offline[1], "upgrade_report_sha256": upgrade_hash,
    }
    with TemporaryDirectory(dir=directory, prefix="receipt-") as scratch:
        output = Path(scratch) / RECEIPT
        output.write_text(json.dumps(receipt, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
        output.replace(path)


def checked_pins(commit, sums):
    if not re.fullmatch(r"[0-9a-f]{40}", commit) or not re.fullmatch(SHA256, sums):
        raise ValueError("Expected the exact commit and checksum-list digest.")
    return commit, sums


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    manual = commands.add_parser("record")
    manual.add_argument("--directory", type=Path, required=True)
    manual.add_argument("--commit", required=True)
    manual.add_argument("--sums-sha256", required=True)
    for scenario in ("light", "offline", "upgrade"):
        manual.add_argument(f"--{scenario}-report", type=Path, required=True)
    args = parser.parse_args()
    try:
        commit, sums = checked_pins(args.commit, args.sums_sha256)
        record(args.directory.resolve(strict=True), commit, sums, args.light_report,
               args.offline_report, args.upgrade_report)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.exit(1, f"Stable installation evidence: {error}\n")


if __name__ == "__main__":
    main()
