# Branch review and completion plan

## Review scope

Reviewed the current branch at `0c96d2e` (the available checkout's only branch commit), the React/Tauri feature wiring, project status documentation, and the existing CI workflows. This is a source-level audit, not a claim that hardware audio was exercised.

## Completeness assessment

| Area | Assessment | Remaining validation/work |
|---|---|---|
| React dashboard, routing matrix, device list, FX controls, presets | UI components and Tauri IPC calls are present. | Run end-to-end against a live backend; verify error/loading/empty states and persisted edits. Browser preview fallback data must not be mistaken for operational audio. |
| Status panel, theme, start-minimized, shortcuts | Feature work is present in the current implementation. | Exercise native window/tray behavior on each supported OS; verify shortcut conflicts and system-theme changes. |
| Audio capture/output and routing | Rust modules and command handlers exist, but device/driver integration is platform-dependent. | Build/run on Windows, macOS, Linux; validate real loopback capture, output, device hotplug, channel/sample-rate negotiation, and latency. |
| DSP | Controls and DSP module exist. | Validate algorithm correctness and real-time safety with audio fixtures, clipping/NaN cases, and parameter boundary tests. |
| Virtual devices | External-driver workflow is documented; this application does not ship a universal virtual driver. | Provide/validate per-platform setup and graceful behavior when a driver is missing. |
| Mobile/network audio | Described as future work; no companion application is in the repository. | Treat as a separate project milestone: transport, discovery/pairing, authentication, reconnect, and security tests. |
| Automated verification | The branch has no frontend test framework/test files. CI workflows previously invoked npm using a nonexistent package-lock and ran ESLint without declaring it. | CI now uses the repository's pnpm lock, builds/typechecks frontend, and runs Rust formatting/tests/clippy. Add component and IPC integration tests as follow-up work. |

## Changes in this review

- Repaired frontend/backend quality workflow commands to match the checked-in pnpm lockfile and declared toolchain.
- Repaired the build workflow to install with pnpm, invoke the local Tauri CLI, and use the current Linux AppIndicator package name; CI now also triggers for pull requests targeting this repository’s `development` base branch.
- Reworked global UI styling with responsive layouts, consistent surfaces, type hierarchy, visible focus states, and light/dark theme tokens.
- Replaced the fabricated mobile pairing QR with an explicit not-yet-implemented state and labeled fallback devices as preview-only.
- Settings persistence failures now revert the UI and show an error; Ctrl/Cmd+M applies global mute/unmute consistently and avoids intercepting text-entry controls.
- Made route creation idempotent and added backend validation/tests for route endpoints and volume bounds.
- Capture streams now receive a stop signal and are joined when their last route is removed; output stream workers receive stop signals when outputs are no longer routed. Preset loading reconciles its source capture set and reports unavailable capture sources; frontend refreshes the saved route state after a partial load failure.
- Added per-route peak/RMS measurements after processing and route gain; the dashboard meters now consume actual routed sample peaks in dBFS instead of fabricating a level from packet counts. These are not LUFS meters or raw pre-FX input measurements.

## Completion plan (priority order)

1. **Establish repeatable verification:** make CI green on all three desktop platforms; add Vitest/React Testing Library coverage for route editing, presets, settings, and backend failure states; add Rust unit/integration tests for route validation, DSP, and serialization.
2. **Audio correctness:** define supported device formats and route lifecycle; implement/test hotplug and stream teardown; verify DSP is allocation-free on the real-time callback and measure end-to-end latency under load.
3. **Native UX and resilience:** test minimize/tray/restore and keyboard shortcuts on all OSes; persist settings safely; make missing drivers and unavailable devices explicit, actionable states rather than silently presenting mocks.
4. **UI/design follow-through:** the responsive styling, focus visibility, and backend-unavailable state are now improved. Still consolidate state/IPC behind a typed service, add automated accessibility and interaction tests, and review screenshots at desktop and narrow widths.
5. **Ship readiness:** document verified OS/driver combinations, signing/install/update behavior, privacy/security boundaries, and support limitations. Keep mobile/network streaming out of the “complete” feature list until its app and threat model exist.

## Cross-check against the supplied implementation plan

The plan’s “implemented and verified” summary does **not** match the source currently present on this branch. A source audit found:

- The audio backend enumerates devices with index-based `mic_N`/`out_N` IDs; it does not expose stable WASAPI endpoint IDs or per-speaker loopback devices. Windows loopback is only the default endpoint.
- `DeviceType::AudioFile` and the Symphonia dependency exist, but there is no file picker/decoder/playback command or active file source pipeline in `audio.rs` or `commands.rs`.
- The router forwards each input packet independently to an output stream. It does not implement an aligned multi-source output mixer; route state has no pan or solo fields.
- Route stream handles are detached/infinite-loop threads; removing a route drops map entries but does not signal/join capture/output workers. No stream hotplug/reconciliation loop or restart policy was found.
- Configured sample rate and buffer values are reported by the status command but are not applied when opening CPAL streams. The current route output stream uses the device default format/config.
- At the start of this audit there were 19 `#[test]` declarations, not the 24 stated in the supplied plan. This pass adds three meter-statistics unit tests; the current source has 22 test declarations. No frontend test suite exists, and Rust tests have not been executed in this environment.

Accordingly, the supplied plan’s completed claims are treated as unverified or absent until implemented and tested. The current PR only adds endpoint/volume validation tests and duplicate-route idempotence; it does not complete the product plan.

## Local verification limits

`corepack pnpm build` completed successfully (TypeScript check plus Vite production bundle). The `pnpm` shim itself is not on PATH, so invoke pnpm through Corepack in this environment. Rust/Cargo are not installed here, so Rust tests, formatting, Clippy, and native builds could not be run locally. No physical audio device or OS-specific driver was available for hardware validation. CI checks and platform hardware tests must still pass before treating desktop audio behavior as verified.
