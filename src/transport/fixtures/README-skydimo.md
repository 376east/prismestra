# Skydimo native fixture provenance

`skydimo-native.tsv` is public synthetic test data produced by compiling the **actual unchanged** OpenRGB Skydimo driver with memory-only serial mocks. It contains no machine identifiers or captured hardware data. The Rust module tests use this checked-in fixture directly; they do not require the ignored `work` directory or a C++ compiler.

The controller source bytes match these public OpenRGB files at revision `6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43`.

| Source | SHA-256 |
| --- | --- |
| [`SkydimoSerialController.cpp`](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/SkydimoSerialController/SkydimoSerialController.cpp) | `1642d5b4b9748bf99d334c8af45adb253b8f6c37dd31cdc55d18b736432cdbab` |
| [`SkydimoSerialController.h`](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/Controllers/SkydimoSerialController/SkydimoSerialController.h) | `110c7bb2ae52f870d966af6335b1bbc0eb308d52955a39abf85ce904f19dcfd1` |

## Run the checked-in test

```sh
cargo test --locked --lib transport::skydimo
```

## Historical regeneration

The original Windows run used the local `work/skydimo-protocol/` bundle, which Git ignores. It contained `build_oracle.py`, `oracle.cpp`, serial mocks, exact `oracle-source/` snapshots, the full native `oracle.tsv`, hashes and a standalone Rust harness. The runner included the original `.cpp` and executed its table, `QueryInfo`, `ConfigureOutput`, `SetMatrixCell` and `WriteFrame`. Mock writes capped each write at seven bytes. All reads and writes stayed in memory.

The regeneration command requires that historical bundle.

```powershell
python ./work/skydimo-protocol/build_oracle.py
```

The local builder used MSVC C++17 and verified the source and fixture hashes. Initial complete native output SHA-256 is `84c7f72a0f685175a7ab7cdf5463656f897df6f2fea67a6904690a8c299f2845`.

TSV schema:

The final empty matrix field for strip/resizable models is a semantic trailing tab. `.gitattributes` preserves this fixture byte-for-byte and permits that empty final column.

- `M`: ID, layout enum integer, initial/min/max LED counts, resizable flag, width, height, comma-separated cell positions in increasing native LED-index order. This is a lossless sparse encoding of the full row-major map; the Rust test reconstructs every cell including holes. There are **42** native model records.
- `P`: count, full uppercase hexadecimal packet. Counts: **1, 2, 51, 77, 150, 253, 255, 256, 257, 300, 1024**. Input channels at index `i`: `(37*i+17, 73*i+29, 101*i+43) mod 256`.
- `I`: hexadecimal synthetic response, success flag, model, serial. Seven cases cover casing, default serial, binary serial/NUL/comma bytes, CR/LF trimming, short/wrong-prefix rejection.

Deliberate Rust validation differences: raw response at most 63 bytes; exactly six ASCII alphanumeric model characters with SK prefix, followed only by an optional immediate comma and binary serial; frames require 1..=1024 colors. Valid unknown IDs parse but model lookup returns `None`. These stricter rejection boundaries have separate Rust assertions rather than a claim of C++ equivalence.

This proves finite protocol/layout behavior in CPU tests. It does not establish real serial transport, device discovery, physical LED direction, or visual appearance.
