"""Compile the pinned OpenRGB PC backend with qmake and jom."""

import argparse
from contextlib import contextmanager, ExitStack
import os
from pathlib import Path
import shutil
import subprocess

if __package__:
    from .build_hidapi import msvc_environment, sha256
else:
    from build_hidapi import msvc_environment, sha256


REVISION = "6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43"


@contextmanager
def build_lock(path):
    import msvcrt

    with path.open("a+b") as lock:
        lock.seek(0)
        msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        yield
    # Closing the file releases the lock, including on failure.


def build_environment(vsdevcmd, pins, *tool_dirs):
    env = os.environ.copy()
    system = Path(os.environ["SystemRoot"])
    # Limit the inherited PATH before running Visual Studio's setup batch file.
    env["PATH"] = os.pathsep.join(map(str, (system / "System32", system, *tool_dirs)))
    return msvc_environment(vsdevcmd, pins, base_env=env)


@contextmanager
def mapped_paths(*paths):
    subst = Path(os.environ["SystemRoot"]) / "System32/subst.exe"
    drives = [f"{letter}:" for letter in "ZYXWVU" if not Path(f"{letter}:/").exists()]
    if len(drives) < len(paths):
        raise ValueError(f"{len(paths)} temporary unused drive letters are required")
    with ExitStack() as cleanup:
        mapped = []
        for drive, path in zip(drives, paths):
            subprocess.run([subst, drive, path.parent], check=True)
            cleanup.callback(subprocess.run, [subst, drive, "/D"], check=True)
            mapped.append(f"{drive}/{path.name}")
        yield mapped


def run_logged(args, *, cwd, env, timeout, stdout, stderr):
    with stdout.open("wb") as out, stderr.open("wb") as err:
        try:
            subprocess.run(args, cwd=cwd, env=env, timeout=timeout, check=True,
                           stdout=out, stderr=err, creationflags=subprocess.CREATE_NO_WINDOW)
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError(f"{args[0]} exceeded {timeout} seconds. Inspect {stderr} and {stdout}") from exc
        except subprocess.CalledProcessError as exc:
            raise RuntimeError(f"{args[0]} failed ({exc.returncode}). Inspect {stderr} and {stdout}") from exc


def build(source, output, qt, jom, vsdevcmd, pins, jobs):
    source, qt, jom, vsdevcmd = (path.resolve(strict=True) for path in (source, qt, jom, vsdevcmd))
    output = output.resolve()
    if output.is_relative_to(source):
        raise ValueError("Build root must be outside the component source tree")
    git = shutil.which("git")
    if git is None:
        raise ValueError("Git executable could not be established")
    revision = subprocess.check_output([git, "-C", source, "rev-parse", "HEAD"], encoding="ascii").strip()
    if revision != REVISION:
        raise ValueError("Unexpected component source revision")
    output.mkdir(parents=True, exist_ok=True)
    with build_lock(output / ".prismestra-build.lock"), mapped_paths(source, output, qt) as paths:
        mapped_source, mapped_output, mapped_qt = paths
        env = build_environment(vsdevcmd, pins, Path(git).parent)
        env["CL"] = "/MP1"
        # qmake embeds its own path for recursive builds. Use a short path for
        # the tool, source and working directory. Qt 6.8.3's dependency scan
        # overflows on this source tree, so force all objects with jom /A.
        run_logged([f"{mapped_qt}/bin/qmake.exe", "-nodepend", f"{mapped_source}/OpenRGB.pro",
                    "CONFIG+=release", "CONFIG-=debug", "CONFIG-=debug_and_release",
                    "CONFIG+=prismestra_pc_backend"], cwd=mapped_output, env=env, timeout=120,
                   stdout=output / "configure.stdout.log", stderr=output / "configure.log")
        run_logged([jom, "/A", f"-j{jobs}"], cwd=mapped_output, env=env, timeout=1800,
                   stdout=output / "build.log", stderr=output / "build.stderr.log")
        executable = output / "release/OpenRGB.exe"
        print(f"{sha256(executable)}  {executable}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source-root", "build-root", "qt-root", "jom", "vsdevcmd"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--msvc-toolset")
    parser.add_argument("--windows-sdk")
    parser.add_argument("--jobs", type=int, choices=range(1, 9), default=4)
    args = parser.parse_args()
    if bool(args.msvc_toolset) != bool(args.windows_sdk):
        parser.error("Specify both --msvc-toolset and --windows-sdk.")
    pins = {"msvc_toolset": args.msvc_toolset, "windows_sdk": args.windows_sdk} if args.msvc_toolset else None
    build(args.source_root, args.build_root, args.qt_root, args.jom, args.vsdevcmd, pins, args.jobs)


if __name__ == "__main__":
    main()
