# TT LCD protocol corpus

The [historical C++ oracle](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/src/lcd/fixtures/protocol-oracle.cpp) used the original `tt-lcd-plugin/Protocol.h` through `LCD_PROTOCOL_HEADER` and linked the original `Protocol.cpp` with Qt Core 6.8.3. It generated the synthetic corpus offline. The [Rust differential tests](../protocol.rs) read [the checked-in corpus](protocol-native.bin).

## Binary format

All integers are little-endian. The file starts with `LCP1` and a `u32` packet count of 512.

| Packet record field | Encoding |
|---|---|
| Frame length, packet index, seed | Three `u32` values |
| Native report length | `u16`, either 0 or 1,025 |
| Native report | Exact bytes of the indicated length |

Input byte `i` is the low eight bits of `i * 31 + seed` with wrapping unsigned 32-bit arithmetic. The first 255 cases use the maximum frame length of 260,100 bytes and indexes 0 through 254. The remaining cases cover boundaries and deterministic randomized inputs, including invalid requests. A report contains 1,020 payload bytes and uses report ID 0.

The packet records are followed by a `u32` JPEG count of 169. Each record contains a `u32` JPEG length, the JPEG bytes, a `u8` success flag, a `u16` error length and the original UTF-8 error text. Cases include synthetic baseline 480 × 480, 4:4:4 headers, malformed data and size boundaries.

The source JPEG check returns at Start of Scan without entropy decoding. The tests compare structural outcomes and error text. The simulated ACK gate accepts only a 17-byte report with ID 0. Physical delivery, LCD compatibility and the meaning of the ACK payload require separate evidence.
