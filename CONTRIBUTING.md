# Contributing

## Where help is useful

- **Have a listed device?** Try discovery, a static color and a scene. [Report what worked](https://github.com/376east/prismestra/issues/new?template=device.yml) and include the device details below.
- **Want a small code change?** Find a model missing from search under its retail name and [add a verified search alias](#add-a-device-search-alias).
- **Found an app or installer bug?** Share the steps and the expected result, or send a fix with a focused regression check. [Report an app bug](https://github.com/376east/prismestra/issues/new?template=bug.yml)

The [documentation map](docs/README.md) points to the relevant guide, code and tests. The [roadmap](docs/roadmap.md) and [device expansion list](docs/devices/expansion.md) explain where larger work is useful.

## Send your first change

1. Fork the repository, clone your fork and create a branch from `master`.
2. Follow the [development guide](docs/development.md#local-setup) and run the checks relevant to your patch. The catalog and embedded editor checks run on macOS and Linux.
3. Open a PR against `master`. Explain what failed or was missing, what changes for the user and how you checked it. For hardware claims, name the model, firmware and operation you actually tested.

Keep each PR focused on one problem. For a large change, [open a proposal](https://github.com/376east/prismestra/issues/new?template=proposal.yml) or discuss it in an existing issue before splitting the work into reviewable PRs. Use short English commit messages such as `Preserve matrix holes in OpenRGB discovery`.

Rust and the existing Windows desktop stack are the starting point. Small changes should use existing code and dependencies. For a new runtime dependency, backend, architecture or stack change, discuss the need, alternatives, installer impact and maintenance cost before opening a large PR.

## Add a device search alias

1. Find the existing entry for the exact model. For an entry maintained by Prismestra, add the name to its `aliases` array in [`prismestra.json`](docs/devices/prismestra.json). For an inherited OpenRGB entry, add it to `openRgbAliases` in [`catalog.mjs`](docs/devices/catalog.mjs) under the exact OpenRGB device name. These aliases apply to the pinned OpenRGB revision. The [Pages workflow](.github/workflows/device-lookup.yml) regenerates `openrgb.json` from release sources on deploy.
2. Include a model or part-number source in the PR. Keep aliases specific enough to distinguish hardware revisions.
3. Add an assertion to [`lookup.test.mjs`](docs/devices/lookup.test.mjs) that the alias finds the intended entry. Run `node --test docs/devices/lookup.test.mjs` from the repository root.

## Code and evidence

Use English for identifiers, comments and engineering documentation. The interface supports English and Russian. Keep translations in the relevant UI catalog or localized strings and preserve tests that exercise them.

Before adding a new backend, check whether OpenRGB, WLED or Home Assistant already exposes the required operation. Keep discovery separate from activation. Treat transport submission and physical device confirmation as different outcomes. Never add fan or pump writes to a lighting adapter.

For a device report, include its exact model, revision, firmware, connection mode, backend version and the operations you observed. Remove tokens, serial numbers, MAC addresses, private network details and personal paths from attached logs. Do not upload firmware, vendor binaries or captures you cannot redistribute.

Preserve upstream licenses and fixture provenance. New transport tests should use owned temporary files or loopback endpoints, with bounded I/O and a reliable exit path. Physical tests require an explicitly selected device and a recovery path.

Follow the [security policy](SECURITY.md) to report a vulnerability privately.
