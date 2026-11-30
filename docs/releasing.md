# Building a portable release package

Use a clean checkout of the exact commit you verified for the portable package. Packaging requires Python 3.11+, Git, Cargo and a native `x86_64-pc-windows-msvc` toolchain. For the public Windows installers, follow the [Setup release procedure](windows-installer.md#windows-actions-candidates-and-releases).

```powershell
cargo fetch --locked
python scripts/test_package_release.py
python scripts/test_portable_launcher.py
$releaseCommit = git rev-parse HEAD
python scripts/package_release.py --expected-commit $releaseCommit --output C:\builds\prismestra-release
```

The output directory must not already exist. Use a location outside the checkout or inside its ignored `target` directory. A failed attempt leaves its staging files for inspection; choose a new directory when retrying.

The script archives tracked files at the expected commit, vendors the locked registry dependencies, adds a local Cargo source replacement, and builds that source snapshot offline with a fresh Cargo home. It rejects a dirty checkout and custom Rust flags, remaps source paths in compiled diagnostics, rejects remaining source/home paths embedded in the executable, and checks HEAD again after building. The source archive excludes build outputs and local configuration. See the [implementation](../scripts/package_release.py).

Distribute these files together:

- `prismestra-<version>-<commit>-x86_64-pc-windows-msvc.zip`: application, license texts, launch notes and manifest.
- `prismestra-<version>-<commit>-source.zip`: the same tracked source plus dependency sources and an offline Cargo configuration.
- `SHA256SUMS.txt`: hashes of both archives.

`release-manifest.json` records the exact commit, target, compiler, Cargo version, executable hash, upstream license expressions and the selected license alternatives for this GPL-2.0 distribution. It excludes local Cargo paths and package IDs. Upstream notices are retained; a license identifier alone does not replace the license text. The [explicit selection table](../scripts/package_release.py) rejects unreviewed expressions. It chooses permissive alternatives where available without changing the original source license grants.

Apache-2.0-only dependencies cannot be combined into this GPL-2.0-only distribution. See the [Apache Software Foundation compatibility explanation](https://www.apache.org/licenses/GPL-compatibility.html) and [GNU license list](https://www.gnu.org/licenses/license-list.html#apache2). Choosing GPL-3.0 for original project files would not relicense a GPL-2.0-only dependency.

To rebuild from the source archive, install the recorded compiler/toolchain and Windows build tools, then run `cargo build --release --locked --offline --target x86_64-pc-windows-msvc --bin pc-control-ui` inside `prismestra-source`. The archive records the build inputs and commands. Byte-for-byte reproducibility across machines is still unverified.

Before publishing, test the packaged executable with a clean state directory, verify its checksum, and complete the applicable editor, engine lifecycle, device and resource checks. Passing software CI does not certify physical devices. Never package credentials or private hardware bindings. Release artifacts must match the tested final commit.

The MSVC binary dynamically imports `VCRUNTIME140.dll`. The launch notes point to [Microsoft's supported x64 Visual C++ v14 runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist#latest-supported-redistributable-version); the runtime installer is not bundled. Execution on a clean Windows installation without development tools remains a separate acceptance check.

The [portable entry point](portable-launch.md) is `Prismestra.exe`. The package copies its supporting files from an explicit source allowlist and records their hashes in `launch_files_sha256` in the manifest. No `data` directory, personal profile, local connection file or credential is copied into the release. Test direct startup from the extracted package with an isolated writable folder and fixture data.

The Windows CI dispatch with `validation=setup` retains the original Windows x64 portable ZIP as the Actions artifact `prismestra-portable-candidate-<attempt>`. Verify it with the accompanying `SHA256SUMS.txt`, then compare the ZIP's `Prismestra/release-manifest.json` commit and executable hash with the Setup candidate's `commit` and `app_sha256`. Use it to test portable startup against the same app binary as Setup.
