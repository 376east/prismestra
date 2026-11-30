# Output cadence

The OpenRGB Valkyrie driver waits twelve times for 1 ms and once for 33 ms per frame. Windows timer resolution affects how long those waits take. A scene's configured frequency describes the requested rate. Optical refresh requires a separate measurement.

The pinned component requests 1 ms timer resolution while hardware is active and releases it after cleanup. It restores the process's previous timer-throttling policy. The request applies on Windows build 19041 or later and is skipped during diagnostics with detection disabled. API failures leave the default waits in place and log a warning. [Component patch](../components/openrgb/prismestra-pc.patch) · [Windows timer resolution](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod)

A native timer stand measured the same waits in software. The medians were 231 ms with default resolution, 52 ms during the request and 231 ms after release, with twelve samples per phase. The driver's nominal 45 ms of waits alone limits its maximum frame rate to about 22 frames per second.

On Windows, BLE writes wait for WinRT completion to wake the worker. A frame's eight-second budget includes waits, and a timeout or a failed fragment stops the frame. The negotiated MTU, radio and controller can still limit the rate. [BLE submission](../src/transport/ble.rs) · [Windows BLE transport](../src/transport/ble_windows.rs)

When the owned OpenRGB backend loses its parent, it cancels pending detection before waiting for shutdown. The parent allows a 30-second drain. A stuck synchronous kernel operation can still outlast that window. See the [component limitations](openrgb-component-verification.md) and [physical verification status](status.md).
