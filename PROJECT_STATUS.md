# Virtual Audio Cable — Project Status

**Last reviewed:** 2026-12-17

**Status:** Desktop application prototype; frontend production build and TypeScript checks pass locally. Real-device behavior and native builds still require platform testing.

## Implemented in the repository

- React/TypeScript dashboard with routing, device, effects, presets, settings, and status views.
- Tauri v2 command layer for device enumeration, virtual-device metadata, route state, configuration, DSP settings, and preset import/export/persistence.
- Rust audio, DSP, device, and routing modules.
- Theme selection, start-minimized configuration, keyboard shortcuts, status/diagnostics UI.
- Cross-platform build and quality workflows (frontend via pnpm; Rust format, tests, and Clippy).

“Implemented” means source-level implementation exists; it does not imply verified behavior on every OS, device, or driver. Virtual-device records managed by the app are not themselves OS audio drivers.

## Not complete / needs verification

- Real-time capture/playback and routing across supported operating systems and external virtual drivers.
- Device hotplug, stream lifecycle, format negotiation, measurable latency, and audio quality under load.
- DSP correctness and real-time safety using audio fixtures and boundary tests.
- Native tray/minimize/restore and shortcut behavior on Windows, macOS, and Linux.
- Automated frontend/component/IPC test suite; currently no frontend test framework or test files are present.
- Mobile companion, discovery/pairing, and network streaming (not present in this repository).

See [WORK_REVIEW.md](WORK_REVIEW.md) for the detailed completeness assessment and prioritized completion plan. See [FUNCTIONALITY_GUIDE.md](FUNCTIONALITY_GUIDE.md) for a validation checklist.

## Development

Install Node.js and pnpm, then:

```sh
pnpm install --frozen-lockfile
pnpm build                 # TypeScript check and production frontend bundle
pnpm tauri:dev             # Native desktop app; requires Rust and OS prerequisites
```

For Rust checks:

```sh
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

Use the platform prerequisites in [INSTALL.md](INSTALL.md) and install an appropriate external virtual audio driver using [DRIVER_INSTALL.md](DRIVER_INSTALL.md). A browser-only frontend build does not validate audio hardware behavior.

## Performance goals (not yet demonstrated)

The latency and CPU figures in [ARCHITECTURE.md](ARCHITECTURE.md) are design targets, not measured results. Record OS, driver, device format, buffer size, and methodology before treating any result as verified.
