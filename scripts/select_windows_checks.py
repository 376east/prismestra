"""Select Windows PR checks from the checked-out merge commit."""

import argparse
from enum import IntEnum
import os
from pathlib import Path
import re
import subprocess
import sys


class Scope(IntEnum):
    QUICK = 0
    SOFTWARE = 1
    APP = 2
    SETUP_LIGHT = 3
    PACKAGE = 4


DIFF_COMMAND = ("git", "diff", "--raw", "-z", "--no-renames", "HEAD^1", "HEAD", "--")
RAW_HEADER = re.compile(
    rb":(000000|100644|100755|120000|160000) (000000|100644|100755|120000|160000)"
    rb" ([0-9a-f]{4,64}) ([0-9a-f]{4,64}) ([ADMT])"
)
ORDINARY_MODE = {
    b"A": (b"000000", b"100644"),
    b"D": (b"100644", b"000000"),
    b"M": (b"100644", b"100644"),
}
WINDOWS_UNSAFE = re.compile(r'[\x00-\x1f\x7f\udc80-\udcff<>:"\\|?*]')
WINDOWS_RESERVED = re.compile(
    r"(?:aux|con(?:in\$|out\$)?|nul|prn|com[1-9¹²³]|lpt[1-9¹²³]) *(?:\.|$)", re.I
)
PACKAGING_NAME = re.compile(
    # The release packager also collects LICENSE-prefixed and *-LICENSE* names.
    r"^(?:authors|copying|copyright|licen[cs]e|metadata|notice)|-license"
    r"|(?:^|[^a-z0-9])"
    r"(?:attribution|authors|copying|copyright|credits|licen[cs]e|licen[cs]es|licensing|"
    r"metadata|notice|notices|ofl|resources?|spdx|unlicense)"
    r"(?:$|[^a-z0-9])",
    re.I,
)

QUICK_PATHS = {
    ".github/ISSUE_TEMPLATE/bug.yml",
    ".github/ISSUE_TEMPLATE/config.yml",
    ".github/ISSUE_TEMPLATE/device.yml",
    ".github/ISSUE_TEMPLATE/proposal.yml",
    ".github/actions/stage-device-lookup/action.yml",
    ".github/workflows/device-lookup.yml",
    "AGENTS.md",
    "CHANGELOG.md",
    "CONTRIBUTING.md",
    "DESIGN.md",
    "PRODUCT.md",
    "README.md",
    "README.ru.md",
    "SECURITY.md",
    "docs/assets/prismestra-nameplate.png",
    "scripts/build_device_model_catalog.py",
    "scripts/test_build_device_model_catalog.py",
    "src/fixtures/README.md",
    "vendor/openrgb2/LOCAL-CHANGES.md",
}
NARRATIVE_FIXTURE_DIRS = {"lcd", "lighting", "sensors", "transport"}
SOFTWARE_PATHS = {
    "examples/ambient_cadence_stand.rs",
    "examples/audio_pulse.rs",
    "examples/lcd_layout_stand.rs",
    "examples/lcd_stand.rs",
    "examples/lcd_timed_stand.rs",
    "examples/pawnio_module_stand.rs",
    "examples/rgb_cadence_stand.rs",
    "examples/runtime_stand.rs",
    "scripts/capture_console_windows.py",
    "scripts/normalize_process_events.py",
    "scripts/shell_acceptance.py",
    "scripts/test_backend_setup.py",
    "scripts/test_helper_clock.py",
    "scripts/test_portable_launcher.py",
    "scripts/test_shell_acceptance.py",
    "tests/devices.rs",
    "tests/fancontrol_source_bindings.rs",
    "tests/fixtures/device-candidates.json",
    "tests/home_assistant_bindings.rs",
    "tests/native_ui_ipc.cjs",
    "tests/openrgb_exe_startup.rs",
    "tests/openrgb_flags.rs",
    "tests/openrgb_pipeline.rs",
    "tests/pc_rgb_pipeline.rs",
    "tests/runtime_pipeline.rs",
    "tests/support/openrgb_peer.rs",
    "tests/wled_pipeline.rs",
}
INNO_PATHS = {
    ".github/workflows/windows.yml",
    "scripts/build_windows_candidate.py",
    "scripts/check_inno_source.py",
    "scripts/installer/prerequisites.lock.json",
    "scripts/package_installer.py",
    "scripts/pinned_setup_download.py",
}
SETUP_LIGHT_PATHS = {"scripts/installer/Prismestra.iss", "scripts/installer/guard-native.iss"}


def parse_raw_diff(raw):
    if not raw:
        return
    fields = raw.split(b"\0")
    if fields[-1] or len(fields) % 2 != 1:
        raise ValueError("incomplete Git raw diff record")
    for header, raw_path in zip(fields[0:-1:2], fields[1::2]):
        match = RAW_HEADER.fullmatch(header)
        if not match or not raw_path:
            raise ValueError("invalid Git raw diff record")
        old_mode, new_mode, old_id, new_id, status = match.groups()
        if any(
            (mode == b"000000") != (not oid.strip(b"0"))
            for mode, oid in ((old_mode, old_id), (new_mode, new_id))
        ):
            raise ValueError("invalid Git raw diff object ID")
        missing_modes = (old_mode == b"000000", new_mode == b"000000")
        if missing_modes != (status == b"A", status == b"D"):
            raise ValueError("invalid Git raw diff status for modes")
        yield raw_path.decode("utf-8", "surrogateescape"), old_mode, new_mode, status


def path_scope(path, old_mode, new_mode, status):
    if (old_mode, new_mode) != ORDINARY_MODE.get(status):
        return Scope.PACKAGE
    parts = path.split("/")
    if WINDOWS_UNSAFE.search(path) or any(
        not part or part.endswith((".", " ")) or WINDOWS_RESERVED.match(part)
        or PACKAGING_NAME.search(part)
        for part in parts
    ):
        return Scope.PACKAGE
    if path in QUICK_PATHS:
        return Scope.QUICK
    if any(part.startswith(".") for part in parts):
        return Scope.PACKAGE

    if path.lower() == "docs/openrgb-component-verification.md":
        return Scope.PACKAGE
    if path.startswith("docs/") and path.endswith(".md"):
        return Scope.QUICK
    if len(parts) == 3 and parts[:2] == ["docs", "validation"] and path.endswith(".json"):
        return Scope.QUICK
    if (
        len(parts) == 4 and parts[0] == "src" and parts[1] in NARRATIVE_FIXTURE_DIRS
        and parts[2] == "fixtures" and path.endswith(".md")
    ):
        return Scope.QUICK
    if path.startswith("docs/devices/") and path.endswith((".css", ".html", ".json", ".mjs")):
        return Scope.QUICK
    if path.startswith("docs/site/") and path.endswith((".css", ".html", ".mjs", ".png", ".svg", ".webp")):
        return Scope.QUICK

    if path in SOFTWARE_PATHS:
        return Scope.SOFTWARE
    if path in SETUP_LIGHT_PATHS and status == b"M":
        return Scope.SETUP_LIGHT
    if path.startswith("src/") and not path.startswith("src/bin/prismestra-legacy-startup/") and path.endswith(".rs"):
        return Scope.APP
    # An added editor asset may introduce a new packaging input.
    if status != b"A" and path.startswith("src/ui/windows/web/") and path.endswith((".css", ".html", ".js", ".svg")):
        return Scope.APP
    return Scope.PACKAGE


def select_checks(raw):
    scope = Scope.QUICK
    inno = False
    # Rename detection is disabled so both sides are checked as separate paths.
    for path, old_mode, new_mode, status in parse_raw_diff(raw):
        scope = max(scope, path_scope(path, old_mode, new_mode, status))
        lowered_path = path.lower()
        inno |= lowered_path in INNO_PATHS or (
            lowered_path.startswith("scripts/installer/")
            and lowered_path.count("/") == 2
            and lowered_path.endswith(".iss")
        )
    return scope, inno


def release_version(trailers):
    requested = [line for line in trailers.splitlines()
                 if line.lower().startswith(b"prismestra-setup-candidate:")]
    if not requested:
        return None
    pattern = rb"Prismestra-Setup-Candidate: ((?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}\.0)"
    match = re.fullmatch(pattern, requested[0])
    if len(requested) != 1 or match is None:
        raise ValueError("Expected one Prismestra-Setup-Candidate trailer with a four-part .0 version")
    version = match[1].decode("ascii")
    if any(int(part) > 65535 for part in version.split(".")):
        raise ValueError("Installer version fields must fit in 16 bits")
    return version


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github-output", action="store_true")
    parser.add_argument("--release-request", action="store_true")
    args = parser.parse_args()
    try:
        if args.release_request:
            message = subprocess.check_output(("git", "log", "-1", "--format=%B"))
            trailers = subprocess.check_output(("git", "interpret-trailers", "--parse"), input=message)
            version = release_version(trailers)
            output = f"version={version}\n" if version is not None else ""
        else:
            raw = subprocess.run(DIFF_COMMAND, check=True, stdout=subprocess.PIPE).stdout
            scope, inno = select_checks(raw)
            output = f"scope={scope.name.lower()}\ninno={str(inno).lower()}\n"
        if args.github_output and output:
            with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as stream:
                stream.write(output)
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        action = "read the release candidate request" if args.release_request else "determine the PR check scope"
        print(f"Could not {action}: {error}", file=sys.stderr)
        return 1

    print(output, end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
