# Lighting fixtures

These offline fixtures contain synthetic RGB, arithmetic and profile data. The Rust tests read the checked-in files without a C++ compiler, an installed app or hardware.

## C++ oracles

| Source | Reference implementation |
|---|---|
| [Protocol](protocol-oracle.cpp) | Original door `Protocol.cpp` |
| [Math](math-oracle.cpp) | Original OpenRGB `hsv.cpp` and `SimplexNoise.cpp` |
| [Patterns](patterns-oracle.cpp) | Breathing and RainbowWave step arithmetic with the original `hsv.cpp` |
| [Noise](noise-oracle.cpp) | NoiseMap step and color arithmetic with the original HSV and Simplex sources |
| [Gradient](gradient-oracle.cpp) and [gradient palettes](gradient-palettes-oracle.cpp) | NoiseMap gradient generation using Qt 6.8.3 `QPainter` |

The original build used MSVC C++17. The Qt oracles also used `/Zc:__cplusplus`, `/permissive-` and Qt Core/Gui. The executables emit their named fixture files in the working directory. Run the noise oracle with `gradient-fixtures.bin` in that directory. The oracles use GPL-2.0-or-later OpenRGB Effects and MIT HSV/Simplex code. See the HSV source notice and the [SimplexNoise license](SimplexNoise-LICENSE.txt).

## Record formats

- Math records are 26 bytes. They contain hue as `u32`, saturation and value as `u8`, the converted RGB as `u32`, and four `f32` values for X, Y, Z and expected noise.
- Patterns and noise use packed `u32` OpenRGB colors (`0xBBGGRR`). Multi-byte fields are little-endian.
- The base gradient corpus contains eight palettes with 100 RGB triplets each. The extended corpus contains 8,192 records. Each has a one-byte palette length, that many RGB triplets, and 100 output RGB triplets. [Qt source and test coverage](qt-gradient-sources.md)
- The door protocol records contain six `u8` fields for RGB, brightness, segment count and sequence, followed by a one-byte length and the packet bytes.

The [scene profile corpus](scene-profile-native.json) was extracted byte for byte from the earlier inline Rust test. It carries one synthetic base profile and 29 read, compose and validation cases. The local C++ oracle compiled the neighboring `SceneEffects.cpp` with `SCENE_EFFECTS_LOGIC_ONLY`. The [Rust test](../profile.rs) covers effect changes, speed limits, RGB order, the noise template, malformed values, preservation of unowned fields and numeric equality. The corpus covers those 29 inputs. UI, providers and physical outputs have separate verification.
