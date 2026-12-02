# Synthetic FanControl wire corpus

The [historical C++ oracle](https://github.com/376east/prismestra/blob/ff279870cccebd3364efc66a9a883f2f2846f5a7/src/lcd/fixtures/fancontrol-wire-oracle.cpp) used the original `TemperatureSensors.cpp` with `TT_SENSOR_TEST`, `TT_LCD_OFFLINE_TRANSPORT` and Qt Core 6.8.3. It selected the original header through `FANCONTROL_SENSOR_HEADER` and generated the corpus from synthetic inputs offline. [Checked-in corpus](fancontrol-native.bin) · [Rust differential test](../fancontrol_wire.rs)

## Binary format

All integers are little-endian. The file starts with `FWN1` and a `u32` count of 60. Each blob is a `u32` length followed by its bytes.

| Operation | Input | Expected output |
|---|---|---|
| `0` (request) | Deadline as `i64` | Success flag as `u8`, then a blob containing request bytes or error text |
| `1` (payload) | One blob | Snapshot |
| `2` (packet group) | Packet count as `u32`, followed by one blob per packet | Snapshot |

A snapshot contains a `u8` success flag, a UTF-8 error blob and a `u32` reading count. Each reading contains UTF-8 blobs for ID, name and origin, followed by Celsius as a little-endian `f64`.

## Checks and scope

The corpus contains seven request deadlines, 33 payloads and 20 packet groups. The Rust test matches request bytes, readings and acceptance in 59 cases. The last case (index 59) records a deliberate difference. Qt buffers an incomplete final UTF-8 trailer detail, while Rust rejects it. Other metadata errors may use different wording. The local generation report also records a difference between the native DIMM newline regex and Rust's stricter suffix check.

Cases cover defaults and type 3, absent value and zero, finite temperatures, duplicate metadata and IDs, unknown protobuf fields, groups, malformed payloads, separate and coalesced unary packets, separate raw payload, trailers/status and request deadlines. The corpus checks the offline parser. It supplies no evidence for live provider acceptance, physical acquisition timestamps or exhaustive protobuf compatibility.
