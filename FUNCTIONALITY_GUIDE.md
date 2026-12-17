# VAC Functional Guide

This guide covers:
- what is implemented and functional,
- how to validate it end-to-end,
- required Windows build tooling for Tauri/Rust,
- and a final activity checklist.

## 1) Current Functional Scope

### Frontend
- Device listing for microphones, physical speakers, Windows speaker loopbacks, installed virtual endpoints, and audio files.
- Routing matrix with add/remove, per-route volume, mute, solo, and pan controls.
- FX chain UI, presets, runtime settings, diagnostics, driver status, and native audio-file selection.
- The mobile tab is intentionally marked as unavailable until a real companion protocol exists.
- Preset save/load/delete/export/import actions.
- Toast notifications for success/error on backend actions.

### Backend (Tauri/Rust)
- CPAL device enumeration plus Windows WASAPI endpoint identity and default/per-device loopback capture.
- Real physical and installed virtual output streams with route mixing, sample-rate conversion, channel mapping, bounded queues, pan, solo, and output limiting.
- Routing state management (`set_route`, `remove_route`, `get_routes`, `set_volume`, `set_mute`, `set_solo`, `set_pan`).
- Live DSP settings persistence per input device (`set_device_dsp`, `get_device_dsp`) with stateful EQ/compressor processing and signal metering.
- Symphonia audio-file inputs with looped playback, DSP, routing, and removal.
- Virtual-driver detection and runtime sample-rate/buffer reconfiguration.
- Preset persistence to disk (`save_preset`, `load_preset`, `get_presets`, `delete_preset`).
- Preset export/import (`export_preset`, `import_preset`).

## 2) Activity Checklist (Completion)

- [x] Rewired shared backend app state.
- [x] Implemented missing routing/device commands.
- [x] Implemented preset persistence commands.
- [x] Added DSP settings model and DSP pipeline usage in capture path.
- [x] Wired frontend route/preset/device actions to backend commands.
- [x] Added UX toasts for action failures and key successes.
- [x] Added preset export/import commands and UI wiring.
- [x] Fixed Add Route button behavior.
- [x] Frontend type/build check passes (`npm run build`).
- [x] Native unit tests pass (`cargo test --manifest-path src-tauri/Cargo.toml`).
- [x] Windows loopback can target the default speaker or a specific active output.
- [x] Routes are validated against currently enumerated devices before capture starts.
- [x] Stable route fields include solo and pan and are persisted in presets.

## 3) End-to-End Validation Steps

Run these from project root:

```powershell
npm install
npm run build
```

Then run Tauri app:

```powershell
npm run tauri:dev
```

Validation flow in app:
1. Install a real virtual driver such as VB-Cable, then open **Devices** and refresh the inventory.
2. Open **Dashboard**, add a route, move volume, toggle mute.
3. Open **FX Chain**, modify gain/noise gate/EQ/compressor.
4. Open **Presets**, save a preset, load it, delete it.
5. Export preset to JSON and re-import it.
6. Confirm toast messages appear on action success/failure.

## 4) Windows Tooling Required (Tauri + Rust)

If Rust/Tauri compile fails with errors such as missing `excpt.h` or `msvcrt.lib`, install/fix the following.

### Required installs
1. **Visual Studio 2022 Build Tools** (or full VS 2022).
2. Workload: **Desktop development with C++**.
3. Individual components:
   - **MSVC v143 - VS 2022 C++ x64/x86 build tools**
   - **Windows 10 SDK (10.0.19041+)** or **Windows 11 SDK (10.0.22621+)**
   - **C++ CMake tools for Windows** (recommended)
4. Rust toolchain:
   - `rustup default stable-x86_64-pc-windows-msvc`

### Verify from terminal

```powershell
rustup show
where cl
where link
```

You should see MSVC `cl.exe` and `link.exe` paths from VS 2022.

### Recommended shell
Use **x64 Native Tools Command Prompt for VS 2022** or a terminal launched after `VsDevCmd.bat`, then run:

```powershell
cd D:\Projects\VAC
npm run tauri:dev
```

## 5) Notes / Limitations

- VAC detects and routes to installed virtual drivers; it does not create signed OS endpoints from an in-memory object.
- Real OS-level loopback/routing still depends on the installed virtual audio driver stack (VB-Cable/BlackHole/PipeWire equivalents).
- Native hotplug notifications, independent mix buses, application/session capture, network audio, recording, and mobile pairing are not implemented yet. The current build uses periodic device rescans and retries failed route captures.

## 6) Quick Troubleshooting

- `Cannot open include file: excpt.h`:
  - C++ workload/Windows SDK incomplete; reinstall required components above.
- `LNK1104: cannot open file msvcrt.lib`:
  - MSVC runtime libs not available in current shell; use VS Native Tools prompt.
- Frontend works but Tauri fails:
  - Run `npm run build` first to isolate frontend vs native toolchain issue.
