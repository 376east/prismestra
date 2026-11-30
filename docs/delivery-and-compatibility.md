# Delivery and coexistence contract

Windows Setup installs Prismestra and its private OpenRGB backend together. The portable build uses an explicitly configured backend or an external SDK6 server. See the [Windows installer guide](windows-installer.md) and [portable launch](portable-launch.md) for the two setup paths.

## The ordinary user's path

1. Run Windows Setup from the account that will use Prismestra and approve the Windows elevation prompt. Setup offers PawnIO for supported low-level PC lighting. Some RAM and SMBus devices need administrator-authorized access.
2. Open Prismestra from the Start menu. It restores the saved scene or looks for supported local devices on first launch. Open **Devices** to check the results and **Connections** to finish any manual setup.
3. Open **Scenes** and choose **Apply scene** on the scene you want. Closing the editor keeps the scene running. **Exit Prismestra** in the notification area closes the application and releases its outputs.

If a device is unavailable, check its status in **Devices**. Independent devices can keep running while the affected one recovers. [Device connections](universal-connections.md#recover-a-device-connection)

## Ship a known component with the application

Setup contains a pinned, headless build derived from OpenRGB. Prismestra uses its own backend files, configuration and loopback endpoint. An external SDK6 server is available through an explicit connection. Prismestra checks ownership of its managed endpoint before using it. [Managed OpenRGB](managed-openrgb.md)

Keep changes against a pinned upstream revision and publish the corresponding source, build recipes, patches and notices with the binary. Make changes upstream when possible. [Component source and verification](openrgb-component-verification.md) · [OpenRGB license](../components/openrgb/licenses/OpenRGB-GPL-2.0.txt) · [Packaging and licensing](releasing.md)

## Trust and updates

Release notes identify the source revision and the SHA-256 of each installer. Setup replaces application and backend files together, preserves per-user data and verifies the files before completing an upgrade. The app's update check opens the official release page so the user can download and run Setup. See the [installer guide](windows-installer.md#install-and-use) and [upgrade recovery](windows-installer.md#upgrade-recovery).

Windows signing and bit-for-bit reproducibility remain open. See [verified status](status.md) for the checks that apply to each release.

## FanControl and other applications

Keep FanControl or your existing cooling software in charge of fans and pumps. Assign each lighting controller to one writer. Even when the applications perform different functions, lighting and sensor monitoring may share hardware buses. Prismestra only stops processes and releases resources it owns. [Coexistence and recovery](managed-openrgb.md#coexistence-with-other-software)

A 15 November 2026 evaluation recovered RAM output after a controlled SMBus hold and release. The same receipt records an earlier trial with an SMBus wait longer than 140 seconds. A later app-only restart on that kit left RAM deferred while two independent HID controllers returned. A read-only query found a live FanControl thread holding the SMBus mutex. Inspection of the installed BlackSharp 1.2.2.0 dependency found that its guard did not release ownership acquired through `WAIT_ABANDONED`. Thread-stack inspection was denied, so the original cause of the hold remains unknown. [Evaluation receipt](validation/headless-component-20261115.json) · [Pinned upstream WorldMutex](https://github.com/Blacktempel/BlackSharp/blob/5186aacd01e7283c60b9dd2b99c2d648015ead75/BlackSharp.Core/Interop/Windows/Mutexes/WorldMutex.cs) · [Windows mutex semantics](https://learn.microsoft.com/en-us/windows/win32/sync/mutex-objects)

## What reuse can and cannot provide

OpenRGB provides broad PC lighting coverage. Prismestra also implements direct Bluetooth, USB, serial and network connections for specific devices and protocols. Before adding a vendor adapter, check whether the existing routes can control the hardware. RGB.NET is a provider library whose providers may require a vendor SDK or service. Artemis and Aurora are integration references. [RGB.NET](https://github.com/DarthAffe/RGB.NET) · [Artemis license](https://github.com/Artemis-RGB/Artemis/blob/master/LICENSE) · [Aurora OpenRGB setup](https://project-aurora.com/Docs/devices/openrgb/)

Nexus openrgb-headless provides the Qt-free OpenRGB base. The Prismestra patch adds initial busy-bus deferral. Contention after discovery has begun can leave the inventory partial, and a kernel driver call can still hang. [Pinned upstream source](https://github.com/hello-nexus/openrgb-headless/blob/6bf7d9f5348be41dcf6a45dc7ad57f00b0b69b43/MAINTAINING.md) · [Busy shared bus](openrgb-component-verification.md#busy-shared-bus)

## Release gates for this path

- Hosted Windows release checks cover Light and Offline installation and ordinary-account launch, plus an update from the pinned stable release with the saved profile and bindings preserved. [Verified status](status.md)
- Pending clean client checks cover fresh Windows 10 and Windows 11 installation and prerequisite handling. [Clean client installation](windows-installer.md#clean-client-installation)
- Pending physical checks cover visible output at sign-in, recovery after reconnect, ownership handoff and continued cooling on the tested kit. [Physical acceptance](openrgb-component-verification.md#physical-acceptance)
