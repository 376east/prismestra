"""Build the standalone user-mode dependencies from verified, extracted sources."""

import argparse
from pathlib import Path
import shutil
import subprocess

if __package__:
    from .build_hidapi import sha256
    from .build_openrgb import build_environment, build_lock
else:
    from build_hidapi import sha256
    from build_openrgb import build_environment, build_lock


def build(hidapi, pawnio, output, cmake, ninja, vsdevcmd):
    hidapi, pawnio, cmake, ninja, vsdevcmd = (
        path.resolve(strict=True) for path in (hidapi, pawnio, cmake, ninja, vsdevcmd)
    )
    for source in (hidapi / "windows/hid.c", pawnio / "PawnIOLib/PawnIOLib.cpp"):
        if not source.is_file():
            raise ValueError(f"Missing source: {source}")
    output = output.resolve()
    if output.is_relative_to(hidapi) or output.is_relative_to(pawnio):
        raise ValueError("Output root must be outside both source trees")
    output.mkdir(parents=True, exist_ok=True)
    log_path = output / "build.log"
    with build_lock(output / ".dependency-build.lock"), log_path.open("ab") as log:
        env = build_environment(vsdevcmd, None)

        def run(*args):
            result = subprocess.run([cmake, *args], env=env, stdout=log, stderr=subprocess.STDOUT)
            if result.returncode:
                raise RuntimeError(f"CMake failed ({result.returncode}). Inspect {log_path}")

        hidapi_build = output / "build/hidapi"
        pawnio_build = output / "build/pawniolib"
        common = ("-G", "Ninja", f"-DCMAKE_MAKE_PROGRAM={ninja}", "-DCMAKE_BUILD_TYPE=Release")
        run("-S", hidapi, "-B", hidapi_build, *common,
            "-DCMAKE_POLICY_VERSION_MINIMUM=3.5", "-DCMAKE_POLICY_DEFAULT_CMP0091=NEW",
            "-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded", "-DHIDAPI_WITH_TESTS=OFF",
            "-DHIDAPI_BUILD_PP_DATA_DUMP=OFF", "-DHIDAPI_BUILD_HIDTEST=OFF")
        run("--build", hidapi_build, "--verbose")
        run("-S", Path(__file__).resolve().parent / "pawniolib", "-B", pawnio_build, *common,
            f"-DPAWN_SOURCE:PATH={pawnio}")
        run("--build", pawnio_build, "--verbose")

        for kind, library, headers in (
            ("hidapi", hidapi_build / "src/windows/hidapi-hotplug",
             [hidapi / "hidapi-hotplug/hidapi.h", hidapi / "windows/hidapi_winapi.h"]),
            ("pawniolib", pawnio_build / "PawnIOLib", [pawnio / "PawnIOLib/include/PawnIOLib.h"]),
        ):
            target = output / "artifacts" / kind
            for directory, files in (
                ("bin", [library.with_suffix(".dll")]),
                ("lib", [library.with_suffix(".lib")]),
                ("include", headers),
            ):
                destination = target / directory
                destination.mkdir(parents=True, exist_ok=True)
                for file in files:
                    shutil.copy2(file, destination)
            dll = target / "bin" / library.with_suffix(".dll").name
            print(f"{sha256(dll)}  {dll}", flush=True)


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Verify the archives against dependency-lock.json before extraction. "
               "Use the candidate builder for the pinned, verified release component.",
    )
    for name in ("hidapi-source", "pawnio-source", "output-root", "cmake", "ninja", "vsdevcmd"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    build(args.hidapi_source, args.pawnio_source, args.output_root, args.cmake, args.ninja, args.vsdevcmd)


if __name__ == "__main__":
    main()
