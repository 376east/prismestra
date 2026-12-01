"""Run the hosted Stable installation scenarios and retain their verified evidence."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
from tempfile import TemporaryDirectory

from component_archive import json_object
from pinned_setup_download import fetch
from verify_candidate import RECEIPT, SHA256, installer_version, verify


INSTALLER = Path(__file__).resolve().parent / "installer"
SCENARIOS = ("light-launch", "offline-launch", "stable-upgrade")
REPORTS = (
    "release-minimum-light-launch/standard-user.json",
    "release-minimum-offline-launch/standard-user.json",
    "release-minimum-stable-upgrade/production-upgrade-minimum.json",
)


def baseline():
    return json_object((INSTALLER / "stable-upgrade-baseline.lock.json").read_bytes())


def run_windows_scenario(env):
    if env.get("RUNNER_ENVIRONMENT") != "github-hosted" or env.get("GITHUB_ACTIONS") != "true":
        raise ValueError("Expected a disposable hosted runner.")
    scenario = env["RELEASE_TEST"]
    if scenario not in SCENARIOS:
        raise ValueError(f"Unknown installation scenario: {scenario}")
    temp = Path(env["RUNNER_TEMP"])
    commit, sums = ci_pins(env)
    candidate = verify(temp / "candidate", commit, sums)
    offline = scenario == "offline-launch"
    setup_key = "OfflineSetup" if offline else "Setup"
    manifest_key = "OfflineManifestSha256" if offline else "ManifestSha256"
    names = ["-Installer", candidate[setup_key], "-ManifestSha256", candidate[manifest_key],
             "-Commit", commit, "-ReportDirectory", "evidence", "-DisposableRunner"]
    if scenario == "stable-upgrade":
        pin = baseline()
        version = installer_version(pin["version"])
        if pin["file"] != f"Prismestra-Setup-{version}-x64.exe":
            raise ValueError("Unexpected filename in the pinned Stable upgrade baseline.")
        previous = fetch(temp, pin["file"], pin["source"], pin["sha256"], pin["size"])
        script = "test_offline_setup.ps1"
        names += ["-Sha256", candidate["SetupSha256"], "-PreviousInstaller", str(previous),
                  "-Lightweight", "-MinimumUpgrade"]
    else:
        script = "test_standard_user.ps1"
        names += ["-InstallerSha256", candidate[f"{setup_key}Sha256"]]
    subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File", INSTALLER / script, *names],
                   check=True, env=env)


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


def ci_pins(env):
    return checked_pins(env["GITHUB_SHA"], env["SUMS_SHA256"])


def checked_pins(commit, sums):
    if not re.fullmatch(r"[0-9a-f]{40}", commit) or not re.fullmatch(SHA256, sums):
        raise ValueError("Expected the exact commit and checksum-list digest.")
    return commit, sums


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("ci-install")
    commands.add_parser("ci-retain")
    manual = commands.add_parser("record")
    manual.add_argument("--directory", type=Path, required=True)
    manual.add_argument("--commit", required=True)
    manual.add_argument("--sums-sha256", required=True)
    for scenario in ("light", "offline", "upgrade"):
        manual.add_argument(f"--{scenario}-report", type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.command == "ci-install":
            run_windows_scenario(os.environ)
        elif args.command == "ci-retain":
            temp = Path(os.environ["RUNNER_TEMP"])
            commit, sums = ci_pins(os.environ)
            directory = (temp / "candidate").resolve(strict=True)
            record(directory, commit, sums, *(temp / "minimum-reports" / report for report in REPORTS))
            with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as summary:
                summary.write(f"SHA256SUMS.txt SHA-256: {sums}\n")
        else:
            commit, sums = checked_pins(args.commit, args.sums_sha256)
            record(args.directory.resolve(strict=True), commit, sums, args.light_report,
                   args.offline_report, args.upgrade_report)
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Stable installation evidence: {error}\n")


if __name__ == "__main__":
    main()
