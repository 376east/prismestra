# LCD fixtures

- [Protocol corpus](protocol-provenance.md). The C++ oracle uses the original TT `Protocol.cpp` and Qt Core 6.8.3. The Rust tests compare 512 packet cases byte for byte and check the outcome and error text for 169 structural JPEG cases. The JPEG check stops before entropy decoding. The simulated 17-byte ACK covers the software gate for frame submission.
- [FanControl wire corpus](fancontrol-wire-provenance.md). This contains synthetic requests, protobuf payloads and packet groups for the offline wire parser.
- [Two-frame APNG](two-frame.apng). The synthetic 2 × 2 image holds a red frame for 100 ms and a blue frame for 200 ms. Regenerate it from the repository root with `python src/lcd/fixtures/make-apng-fixture.py`. The generator uses the Python standard library.

The fixtures contain no user images, font files or hardware IDs. Windows tests and examples load the system Segoe UI Black font locally. See the [LCD editor contract](../../../docs/desktop-editor.md) for the rendering and validation scope.
