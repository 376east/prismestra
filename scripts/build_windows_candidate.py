"""Build the Windows CI candidate from checked source and pinned distribution inputs."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import uuid
from zipfile import BadZipFile
from zlib import error as ZlibError

import openrgb_cache
from build_openrgb_component import (
    POWERSHELL, REPO, build_component, checkout, read, recipe, run, verify_openrgb_gitlink,
)
from component_archive import sha256
from package_installer import LEGACY_STARTUP_TOOL, POLICY_TOOL, WEBVIEW_PROBE, write_json
from package_release import retain_binary_zip
from pinned_setup_download import fetch
from windows_build_environment import build_receipt, native_environment, select_vsdevcmd


INSTALLER = REPO / "scripts/installer"
INNO_VERSION = "6.7.4"
INNO_INPUT = (
    f"https://github.com/jrsoftware/issrc/releases/download/is-{INNO_VERSION.replace('.', '_')}/innosetup-{INNO_VERSION}.exe",
    "a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c",
    10604576,
)


def install_inno(root, bootstrap):
    inno = root / "inno"
    run(POWERSHELL, "-NoProfile", "-NonInteractive", "-Command",
        "$params = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=' + [char]34 + "
        "$env:PRISMESTRA_INNO_DIRECTORY + [char]34; "
        "$p = Start-Process -FilePath $env:PRISMESTRA_INNO_BOOTSTRAP "
        "-Wait -PassThru -WindowStyle Hidden -ArgumentList $params; exit $p.ExitCode",
        env=dict(os.environ, PRISMESTRA_INNO_BOOTSTRAP=str(bootstrap),
                 PRISMESTRA_INNO_DIRECTORY=str(inno)))
    return inno / "ISCC.exe"


def load_or_build_component(root, vsdevcmd, cache, key, *, write_cache=False):
    started = time.monotonic()
    existing = cache is not None and (cache.exists() or cache.is_symlink())
    bundle = None
    status = "disabled" if cache is None else "miss"
    if existing:
        try:
            bundle = openrgb_cache.restore(cache, key, root)
            status = "hit"
        except (OSError, ValueError, KeyError, TypeError, RuntimeError, BadZipFile, ZlibError) as error:
            print(f"OpenRGB cache rejected; rebuilding from pins: {error}", flush=True)
            status = "rejected"
    if bundle is None:
        bundle = build_component(root, vsdevcmd)
        if cache is not None and not existing and write_cache:
            try:
                openrgb_cache.save(cache, key, bundle)
                (root / openrgb_cache.READY).touch(exist_ok=False)
            except (OSError, ValueError) as error:
                print(f"OpenRGB component built; cache could not be staged: {error}", flush=True)
    print(f"OpenRGB cache {status}; verified component ready in {time.monotonic() - started:.1f}s"
          f" (SHA-256 {sha256(bundle)})", flush=True)
    return bundle


def package_candidate(root, commit, version, component, prerequisites, iscc, pawnio, vsdevcmd, cache, key,
                      *, release_minimum=False, pr_check=False, light_only=False):
    env = native_environment(vsdevcmd)
    restored = cache is not None and component == cache / openrgb_cache.BUNDLE
    native_build_scope = ["app", "setup_helpers"]
    release_args = []
    if pr_check:
        release_args.extend(("--profile", "ci"))
    if not release_minimum:
        native_build_scope.append("upgrade_route_probe")
        release_args.append("--include-upgrade-route-probe")
    if not restored:
        native_build_scope.append("openrgb_component")
    evidence = build_receipt(env, commit, native_build_scope=native_build_scope)
    if pr_check:
        evidence["cargo_profile"] = "ci"
    evidence["installer_version"] = version
    evidence["openrgb"] = {
        "origin": "verified_cache" if restored else "current_runner",
        "cache_key": key,
        "bundle_sha256": sha256(component),
    }
    evidence["inno"] = {
        "bootstrap_sha256": INNO_INPUT[1],
        "iscc_sha256": sha256(iscc),
        "pinned_version": INNO_VERSION,
    }
    evidence["prerequisites_sha256"] = {path.name: sha256(path) for path in sorted(prerequisites.iterdir())}
    release = root / "release"
    run("cargo", "fetch", "--locked", env=env)
    run(sys.executable, "scripts/package_release.py", "--expected-commit", commit, "--output", release,
        *release_args, env=env)
    binary = release / "binary/Prismestra"
    manifest = read(binary / "release-manifest.json")
    common = ["--app-exe", binary / "Prismestra.exe", "--app-sha256", manifest["executable_sha256"],
              "--component-zip", component, "--component-sha256", evidence["openrgb"]["bundle_sha256"],
              "--expected-commit", commit, "--iscc", iscc]
    production = root / "production"
    offline = root / "production-offline"
    variants = [] if light_only else ["--offline-output", offline]
    run(sys.executable, "scripts/package_installer.py", *common, "--version", version, "--output", production,
        "--release-dir", binary, "--prerequisite-lock", INSTALLER / "prerequisites.lock.json",
        "--prerequisite-dir", prerequisites, "--lightweight", *variants, env=env)
    if light_only:
        evidence["light_setup"] = read(production / "installer-receipt.json")
        write_json(root / "build-receipt.json", evidence)
        return
    candidate = root / "candidate"
    candidate.mkdir()
    executables = {"Prismestra.exe": manifest["executable_sha256"]}
    for output, manifest_name in (
        (production, "install-manifest.json"),
        (offline, "offline-install-manifest.json"),
    ):
        receipt = read(output / "installer-receipt.json")
        setup = output / receipt["installer"]
        shutil.copyfile(setup, candidate / setup.name)
        shutil.copyfile(output / "stage/payload/install-manifest.json", candidate / manifest_name)
        executables[setup.name] = receipt["installer_sha256"]
        for tool in (POLICY_TOOL, LEGACY_STARTUP_TOOL):
            executables[f"{setup.stem}/{tool}"] = sha256(output / "stage/payload" / tool)
        executables[f"{setup.stem}/{WEBVIEW_PROBE}"] = receipt["webview_probe_sha256"]
        print(f"{setup.name}: {receipt['installer_bytes']} bytes (SHA-256 {receipt['installer_sha256']})",
              flush=True)
    receipt = read(production / "installer-receipt.json")
    sources = candidate / f"Prismestra-Sources-{version}.zip"
    recipe("package_installer_source.py", "--app-source", release / manifest["source_archive"],
           "--component", component, "--pawnio-source-tree", pawnio, "--output", sources)
    candidate_hashes = {path.name: sha256(path) for path in sorted(candidate.iterdir())}
    sums = candidate / "SHA256SUMS.txt"
    sums.write_text("".join(f"{digest}  {name}\n" for name, digest in candidate_hashes.items()), encoding="utf-8")
    install_manifests = {
        name: candidate_hashes[name] for name in ("install-manifest.json", "offline-install-manifest.json")
    }
    if not release_minimum:
        retain_binary_zip(release, root / "portable", manifest)

        # These two builds are for the extended repair and lifecycle diagnostics.
        fixtures = root / "fixtures"
        namespace = str(uuid.uuid4())
        (fixtures / "first").mkdir(parents=True)
        route_probe = fixtures / "setup_upgrade_routes.exe"
        shutil.copyfile(release / "build/x86_64-pc-windows-msvc/release/examples" / route_probe.name, route_probe)
        route_probe_sha = sha256(route_probe)
        executables[route_probe.name] = route_probe_sha
        (fixtures / "upgrade-routes.sha256").write_text(route_probe_sha + "\n", encoding="ascii")
        shutil.copyfile(production / "stage/prerequisites" / WEBVIEW_PROBE, fixtures / WEBVIEW_PROBE)
        (fixtures / "webview-probe.sha256").write_text(receipt["webview_probe_sha256"] + "\n", encoding="ascii")
        (fixtures / "namespace.txt").write_text(namespace + "\n", encoding="ascii")
        for name, fixture_version in (("first", "0.0.0.0"), ("upgrade", version)):
            build = root / f"fixture-{name}"
            run(sys.executable, "scripts/package_installer.py", *common, "--version", fixture_version, "--output", build,
                "--test-namespace", namespace, env=env)
            receipt = read(build / "installer-receipt.json")
            executables[f"fixture-{name}/{Path(receipt['installer']).name}"] = receipt["installer_sha256"]
            install_manifests[f"fixture-{name}/install-manifest.json"] = receipt["manifest_sha256"]
            for relative in ("installer-receipt.json", "stage/payload/install-manifest.json", receipt["installer"]):
                destination = fixtures / name / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(build / relative, destination)
    evidence["executables_sha256"] = executables
    evidence["install_manifests_sha256"] = install_manifests
    evidence["sources_sha256"] = candidate_hashes[sources.name]
    evidence["sums_sha256"] = sha256(sums)
    build_receipt_path = root / "build-receipt.json"
    write_json(build_receipt_path, evidence)
    # The receipt pins SHA256SUMS.txt, so the artifact ZIP binds the receipt itself.
    shutil.copyfile(build_receipt_path, candidate / build_receipt_path.name)


def github_outputs(env, **outputs):
    with Path(env["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as stream:
        for key, value in outputs.items():
            if "\n" in str(value) or "\r" in str(value):
                raise ValueError(f"Invalid multiline GitHub output: {key}")
            stream.write(f"{key}={value}\n")


def github_version(env):
    if env["GITHUB_EVENT_NAME"] == "pull_request":
        return "0.0.0.1"
    pin = read(INSTALLER / "stable-upgrade-baseline.lock.json")
    latest = json.loads(subprocess.check_output(
        ["gh", "api", f"repos/{env['GITHUB_REPOSITORY']}/releases/latest"], env=env,
    ))
    tag = latest["tag_name"]
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("Could not identify the published stable release")
    stable = f"{tag[1:]}.0"
    assets = [asset for asset in latest["assets"] if asset["name"] == pin["file"]]
    if stable != pin["version"] or len(assets) != 1 or any(
        assets[0][key] != expected for key, expected in {
            "state": "uploaded", "digest": f"sha256:{pin['sha256']}",
            "size": pin["size"], "browser_download_url": pin["source"],
        }.items()
    ):
        raise ValueError("Update the stable upgrade baseline pin to the current published Setup")
    version = env["REQUESTED_INSTALLER_VERSION"]
    if version == "auto":
        version = f"{tag[1:]}.1"
    if (not re.fullmatch(r"[0-9]+(?:\.[0-9]+){3}", version)
            or tuple(map(int, version.split("."))) <= tuple(map(int, stable.split(".")))):
        raise ValueError(f"Setup version must be newer than the published stable version {stable}")
    return version


def github_build_args(env):
    temp = Path(env["RUNNER_TEMP"])
    args = ["--commit", env["GITHUB_SHA"], "--vsdevcmd", env["VSDEVCMD"],
            "--output", str(temp / "prismestra-candidate")]
    key = env.get("OPENRGB_CACHE_KEY")
    cache_write = env.get("OPENRGB_WRITE") == "true"
    cache_hit = env.get("OPENRGB_HIT") == "true"
    if key and (cache_write or cache_hit):
        args += ["--openrgb-cache", str(temp / "prismestra-openrgb-cache"), "--openrgb-cache-key", key]
        if cache_write:
            args.append("--write-openrgb-cache")
    if env.get("OPENRGB_ONLY") == "true":
        if not (key and cache_write):
            raise ValueError("Warm-up requires a fingerprinted hosted master runner")
        return args + ["--openrgb-only"]
    args += ["--version", env["INSTALLER_VERSION"]]
    if env["GITHUB_EVENT_NAME"] == "pull_request":
        args.append("--pr-check")
    elif env.get("PRODUCTION_ONLY") == "true":
        args.append("--release-minimum")
    if env.get("PR_LIGHT_ONLY") == "true":
        args.append("--light-only")
    return args


def github_build_outputs(env, args):
    outputs = {"openrgb_cache_ready": (args.output / openrgb_cache.READY).is_file()}
    if not (args.openrgb_only or args.light_only):
        attempt = env["GITHUB_RUN_ATTEMPT"]
        outputs["candidate"] = f"prismestra-compiled-{attempt}"
        if not (args.pr_check or args.release_minimum):
            outputs["fixtures"] = f"prismestra-lifecycle-inputs-{attempt}"
        outputs["sums_sha256"] = sha256(args.output / "candidate/SHA256SUMS.txt")
    github_outputs(env, **outputs)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github-step", choices=("toolchain", "version", "build"))
    parser.add_argument("--output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--version")
    parser.add_argument("--vsdevcmd", type=Path)
    parser.add_argument("--openrgb-cache", type=Path)
    parser.add_argument("--openrgb-cache-key")
    parser.add_argument("--write-openrgb-cache", action="store_true")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--openrgb-only", action="store_true")
    mode.add_argument("--release-minimum", action="store_true")
    mode.add_argument("--pr-check", action="store_true")
    parser.add_argument("--light-only", action="store_true")
    args = parser.parse_args(argv)
    github_step = args.github_step
    if github_step == "toolchain":
        github_outputs(os.environ, vsdevcmd=select_vsdevcmd())
        return
    if github_step == "version":
        github_outputs(os.environ, version=github_version(os.environ))
        return
    if github_step == "build":
        args = parser.parse_args(github_build_args(os.environ))
    if args.output is None or args.commit is None:
        parser.error("--output and --commit are required to build a candidate")
    if args.light_only and not args.pr_check:
        parser.error("--light-only requires --pr-check")
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        parser.error("expected a full checkout commit")
    if not args.openrgb_only and (not args.version
            or not re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){3}", args.version)
            or args.version == "0.0.0.0" or any(int(part) > 65535 for part in args.version.split("."))):
        parser.error("expected a nonzero four-part installer version with 16-bit components")
    root = args.output.resolve()
    if root.is_relative_to(REPO):
        parser.error("output must be outside the checkout")
    cache = None if args.openrgb_cache is None else args.openrgb_cache.absolute()
    key = args.openrgb_cache_key
    if (cache is None) != (key is None) or (key is not None and not openrgb_cache.KEY.fullmatch(key)):
        parser.error("an OpenRGB cache directory and exact build key must be supplied together")
    if (args.write_openrgb_cache and cache is None) or (args.openrgb_only and not args.write_openrgb_cache):
        parser.error("OpenRGB warm-up requires an exact cache key and write access")
    if cache is not None and (cache.resolve().is_relative_to(REPO) or cache.resolve().is_relative_to(root)):
        parser.error("OpenRGB cache must be outside both the checkout and candidate output")
    if github_step == "build" and not args.openrgb_only:
        run("rustup", "toolchain", "install", os.environ["RUSTUP_TOOLCHAIN"], "--profile", "minimal")

    build(args, root, cache, key)
    if github_step == "build":
        github_build_outputs(os.environ, args)


def build(args, root, cache, key):
    from package_release import clean_commit

    clean_commit(REPO, args.commit)
    verify_openrgb_gitlink(REPO)
    vsdevcmd = (args.vsdevcmd or select_vsdevcmd()).resolve(strict=True)
    root.mkdir(parents=True)
    if args.openrgb_only:
        component = load_or_build_component(root, vsdevcmd, cache, key, write_cache=True)
        if component != cache / openrgb_cache.BUNDLE:
            if not (root / openrgb_cache.READY).is_file():
                raise ValueError("OpenRGB cache could not be staged for warm-up")
            openrgb_cache.restore(cache, key, root)
        return
    inno_bootstrap = fetch(root, f"innosetup-{INNO_VERSION}.exe", *INNO_INPUT)
    prerequisites = root / "prerequisites"
    prerequisites.mkdir()
    for prerequisite, pin in read(INSTALLER / "prerequisites.lock.json")["packages"].items():
        if args.light_only and prerequisite == "webview2_x64":
            continue
        url = os.environ.get("PRISMESTRA_" + prerequisite.upper() + "_URL") or pin["source"]
        fetch(prerequisites, pin["file"], url, pin["sha256"], pin["size"])
    iscc = install_inno(root, inno_bootstrap)
    component = load_or_build_component(root, vsdevcmd, cache, key, write_cache=args.write_openrgb_cache)
    pawnio = None
    if not args.light_only:
        pawnio = checkout(read(INSTALLER / "pawnio-source.lock.json"), root / "pawnio-source")
        run("git", "-C", pawnio, "submodule", "update", "--init", "--recursive", "--depth=1")
    package_candidate(root, args.commit, args.version, component, prerequisites, iscc, pawnio, vsdevcmd, cache, key,
                      release_minimum=args.release_minimum or args.pr_check,
                      pr_check=args.pr_check, light_only=args.light_only)


if __name__ == "__main__":
    main()
