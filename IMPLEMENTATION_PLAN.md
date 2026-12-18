# VAC Implementation Plan

Status: implementation plan snapshot from 2026-10-26; branch-integrated and re-audited 2026-12-17

This document is the implementation source of truth. The older project-status documents describe the intended architecture, but several items there are UI-only or metadata-only and should not be treated as complete.

## Product Goal

VAC should be a production-grade desktop audio mixer and virtual audio device system. A user must be able to select microphones, line inputs, capture devices, application/system audio, and specific speaker loopbacks as sources; route them to physical outputs and real virtual endpoints; process each source; create independent mixes; save scenes; and verify signal health while audio is running.

The first release should prioritize reliable desktop routing on Windows. macOS and Linux support should use their native audio/session systems rather than pretending that the Windows implementation is portable.

## Audit Summary

### Implemented in source (verification status varies by platform)

- React/Tauri UI, routing matrix, device lists, FX controls, presets, settings, tray shell, and diagnostics panels are wired to the native backend.
- `corepack pnpm build` passes in the current workspace. The source currently declares 25 Rust tests, but Rust/Cargo are unavailable here, so the Rust suite has not been run in this session. Platform builds and physical-device behaviors are not verified by the frontend build.
- Microphone enumeration, physical speaker output, Windows default speaker loopback, and per-speaker loopback capture are implemented.
- Routes mix into a shared output stream with sample-rate conversion, channel mapping, bounded queues, per-route volume, mute, solo, pan, and soft output limiting.
- Stable device identities use Windows WASAPI endpoint IDs where available, with a friendly-name fallback on other platforms.
- DSP settings are applied live to active capture/file pipelines, including stateful EQ and compressor processing.
- Actual peak/RMS/clipping diagnostics feed the UI meters and route health panel.
- Audio files can be selected through the native dialog, decoded with Symphonia, looped as input sources, routed, processed, and removed.
- Runtime sample-rate/buffer changes stop and rebuild active streams. Default preset loading and virtual-driver detection are wired.

### Remaining product work

- VAC still detects and routes to installed virtual drivers; it does not install or create a signed Windows WDM, macOS CoreAudio, or Linux PipeWire endpoint itself.
- Device inventory now rescans every four seconds and retries routes whose capture thread exited after an unplug. Native OS hotplug notifications, endpoint-level route reconciliation, detailed stream-health state, and permission/repair guidance remain.
- The current routing model is still a flat N×M matrix. Independent Monitor/Stream/Voice/VOD buses, master controls, ducking, grouping, recording, and application/session capture remain.
- File playback is a basic looped source. Pause, seek, transport state, soundboard clips, network audio, and mobile microphone pairing remain.
- Native plugin hosting, MIDI/Stream Deck control, undo/redo, cross-platform endpoint adapters, CI hardware tests, signed installers, and performance telemetry remain.

### Explicit remaining task list

**Not all features in the plan are complete.** Independent Monitor/Stream/Voice/VOD buses, mobile/network audio, driver installation and repair, native hotplug notifications, application/session capture, and signed installers remain listed as outstanding. The merge should not be read as confirmation that the full product plan is finished.

- [ ] Implement independent Monitor/Stream/Voice/VOD buses with per-bus outputs, masters, and source routing.
- [ ] Implement an authenticated mobile/network audio source with pairing, jitter handling, reconnect, and status.
- [ ] Provide actionable driver installation/version/repair/uninstall flows; produce signed packages only with platform signing prerequisites.
- [ ] Add native Windows/macOS/Linux hotplug notifications and identity-aware route reconciliation.
- [ ] Add application/session capture where the platform APIs support it, with clear unsupported-platform behavior.
- [ ] Build and smoke-test signed installers/upgrades/rollback on supported platforms.

## Professional Feature Baseline

The feature target is based on the common capabilities of established systems such as Voicemeeter, SteelSeries Sonar, and Elgato Wave Link:

- Multiple physical and virtual inputs and outputs.
- Independent monitor, stream, voice-chat, recording, and VOD mixes.
- Per-source and per-mix volume, mute, solo, pan, routing, and naming.
- Application/system audio routing where the operating system permits it.
- Live peak/RMS meters, clipping indicators, latency, buffer, and device-health status.
- Gain, noise gate, compressor, limiter, parametric EQ, delay, and optional plugin support.
- Per-application grouping and quick controls for common workflows.
- Presets/scenes, automatic startup configuration, import/export migration, and fast switching.
- Hotkeys and a control surface API; MIDI/Stream Deck support can follow the core release.
- Reliable hotplug handling, permission guidance, crash recovery, and signed installers.
- Optional file playback, network audio, soundboard, recording, and mobile microphone sources.

Reference products: [Voicemeeter Banana](https://vb-audio.com/Voicemeeter/banana.htm), [SteelSeries Sonar](https://support.steelseries.com/hc/en-us/articles/16954265292173-How-does-Sonar-work), and [Elgato Wave Link](https://www.elgato.com/ww/en/s/wave-link-app).

## Implementation Phases

### Phase 0: Establish the audio contract [PARTIAL]

- Choose and document the internal stream format: interleaved `f32`, channel layout, nominal sample rate, block size, and timestamp policy.
- Separate device discovery, route state, audio runtime state, and persistence models.
- Add typed errors for device-not-found, permission-denied, unsupported-format, stream-failed, buffer-underrun, and driver-missing states.
- Add a runtime version and schema version to configuration and presets.
- Remove UI entries for sources that are not backed by a runtime implementation, or mark them explicitly as unavailable.

Acceptance: every displayed device and source has a clear capability, state, and error contract.

### Phase 1: Stable device inventory and OS integration [PARTIAL]

- Replace `mic_0`, `out_0`, and `loopback_out_0` with stable endpoint identifiers. Windows now hashes the underlying `IMMDevice` endpoint ID; non-Windows uses a deterministic friendly-name fallback.
- On Windows, use the same endpoint identity for output and loopback capture. Friendly-name matching is still used to open the loopback stream, so endpoint-ID-to-device resolution should be made fully native in the next pass.
- Add device metadata: direction, transport, default status, sample rates, channel count, latency, availability, friendly alias, and last-seen identity.
- Implement refresh and OS hotplug notifications, with route reconciliation when a device is unplugged or renamed. Periodic refresh and capture recovery exist; native notifications and identity-aware reconciliation remain.
- Detect installed virtual drivers and show their health.
- Define platform adapters for Windows/WASAPI, macOS/CoreAudio, and Linux/PipeWire. Keep platform-specific code behind one inventory interface.

Acceptance: a user can select the default speaker or any specific active speaker as an input loopback, and unplug/reconnect without stale routes or silent failure.

### Phase 2: Real virtual endpoints [PARTIAL]

- Windows first: integrate with an installed virtual driver such as VB-Cable, or provide a separately installable signed driver package. The application must not claim that an in-memory object is an OS endpoint.
- macOS: support BlackHole or a signed CoreAudio virtual device strategy.
- Linux: create and manage PipeWire/PulseAudio virtual sinks and monitor sources.
- Driver detection and installation guidance exist. Version checks, repair/uninstall guidance, and an installable signed driver package remain.
- Make virtual endpoint creation/deletion idempotent and persistent across restarts.
- Route VAC output streams into the real virtual endpoint and expose the corresponding virtual microphone/input to other applications.

Acceptance: VAC's virtual output is visible in system sound settings and can be selected as a microphone/input in OBS, Discord, Zoom, and another audio application. Audio survives application restart when the driver remains installed.

### Phase 3: Correct real-time routing engine [PARTIAL]

- The output callback now mixes bounded per-route queues instead of concatenating routes.
- Route gain, mute, solo, pan, channel conversion, resampling, and soft limiting are implemented. Independent master/bus gain and a lock-free audio queue remain.
- Add sample-rate conversion at device boundaries using the existing resampling dependency or an equivalent tested implementation.
- Add mono/stereo/multichannel conversion, channel labels, and downmix/upmix rules.
- Use bounded real-time-safe ring buffers or queues with explicit overflow/underflow policy.
- Add a master limiter/clip protection stage and expose clip counts.
- Add lifecycle handles for output streams and join/stop threads during route removal and application shutdown.
- Apply configured sample rate and buffer size when opening streams, or report the device-selected values instead of displaying a simulated setting.

Acceptance: two or more microphones and speaker loopbacks can feed one output without concatenation, clicks, runaway latency, or clipping; removing the last route stops both capture and output cleanly.

### Phase 4: Live DSP and monitoring [PARTIAL]

- Store each active source/route pipeline behind shared, lock-free or safely swapped runtime state.
- Apply UI changes to active streams without restarting them; debounce slider updates.
- Implement stateful filters with the actual stream sample rate.
- Stateful EQ and compressor processing, live updates, actual peak/RMS/clipping meters, route pan, and output soft limiting are implemented. Gate attack/release/hysteresis, per-bus processing, delay, LUFS, and plugin hosting remain.
- Add bypass, reset, copy/paste settings, and per-source versus per-mix processing stages.
- Add actual peak, RMS, LUFS-style optional metering, clip indicators, and meter decay/hold behavior.
- Add a test-tone/noise source and an input/output monitoring mode for diagnosis.
- Add optional VST3 on Windows and AU on macOS only after the native DSP path is stable.

Acceptance: changing gain, gate, EQ, compressor, and mute while audio is active changes the audible signal immediately and meters show the actual signal level.

### Phase 5: Professional mixer workflows [NEXT]

- Replace the single flat output list with named mix buses such as Monitor, Stream, Voice, and VOD.
- Allow each mix to target one or more physical or virtual outputs.
- Add per-bus master controls, independent source levels, solo, pan, polarity, pre/post-fader selection, and monitor-only routing.
- Add source grouping for applications and categories such as game, chat, music, browser, alerts, and microphone.
- Add optional ducking/side-chain behavior for voice-over-game and similar workflows.
- Add clear source and destination names, aliases, icons, and route status badges.
- Add keyboard shortcuts for mute/solo/scene changes. Add MIDI and Stream Deck control through a documented local API after the core API is stable.

Acceptance: a user can build separate headphone, stream, voice-chat, and recording mixes without changing the other mixes' levels.

### Phase 6: Complete source and destination types [PARTIAL]

- Audio-file validation, decoding, looping, routing, and DSP are implemented. Play/pause, seek, transport state, and per-file gain remain.
- Implement network audio input/output with an explicit protocol, authentication, jitter buffer, clock recovery, packet-loss metrics, and reconnect behavior. Start with RTP/Opus or WebRTC; document the choice.
- Add capture-card and line-in capability through normal OS device enumeration.
- Add Windows application/session audio capture/routing where supported by the platform APIs.
- Add optional soundboard/clip playback and recording of pre-fader or post-fader buses.

Acceptance: every source type shown in the UI can be selected, started, stopped, monitored, and routed with a visible failure state.

### Phase 7: Presets, scenes, and daily-use UX [PARTIAL]

- Version preset files and migrate older schemas.
- Persist stable device identities plus friendly aliases and reconcile missing devices on load.
- The configured default preset loads at startup and unavailable capture sources are reported. Version migration, stable-device alias reconciliation, scenes, undo/redo, and richer tray actions remain.
- Add named scenes with fast switching, confirmation for destructive changes, and undo/redo for routing edits.
- Add refresh, rescan, device test, driver repair, and permission guidance in the Devices view.
- Add tray actions for show/hide, mute all, scene selection, and route health. Keep the application alive in the tray only when explicitly configured.
- Add accessible labels, keyboard navigation, responsive layouts, and clear error/toast messages.

Acceptance: a saved setup can be restored after reboot or device replacement without manual ID editing, and a user can diagnose a failed route from the UI.

### Phase 8: Mobile companion [NOT STARTED]

- Build a small companion client for Android/iOS or a browser-based LAN client.
- Pair through a short-lived signed QR/session token; never accept unauthenticated audio streams.
- Stream phone microphone audio with a jitter buffer, clock correction, packet-loss handling, and reconnect.
- Expose mobile battery, network, latency, and connection status.
- Register the mobile stream as a normal source in the same routing/metering/DSP system.

Acceptance: a phone microphone can be paired on the local network, routed to a physical or virtual output, and recover from a temporary network interruption.

### Phase 9: Verification and release quality [PARTIAL]

- Rust unit coverage now includes resampling, channel mapping, route defaults, pan, limiter behavior, DSP state, and signal statistics. Device reconciliation, preset migration, queue overflow, frontend tests, and hardware tests remain.
- Added Vitest coverage for meter conversions (silence, non-finite, and over-range inputs). Still add component/IPC tests for route toggles, optimistic rollback, presets, device filtering, settings, and error states.
- Add platform integration tests for endpoint enumeration, loopback capture, output creation, virtual-driver detection, and hotplug.
- Add a manual hardware matrix covering microphone, USB interface, Bluetooth headset, HDMI/display audio, multiple speakers, virtual driver, and different sample rates.
- Measure startup time, CPU, memory, end-to-end latency, drift, dropouts, and recovery time.
- Add CI for frontend, Rust, platform builds, linting, packaging, and installer smoke tests.
- Sign installers and document permissions, driver installation, upgrade, rollback, and uninstall.

## Recommended Delivery Order

1. Finish native endpoint identity resolution, hotplug events, route reconciliation, and explicit stream-health errors.
2. Add named Monitor/Stream/Voice/VOD buses with independent masters, source levels, ducking, and recording.
3. Make virtual endpoint setup actionable: driver version/repair checks and signed platform packages or explicit external-driver onboarding.
4. Complete file transport, soundboard, application/session capture, and authenticated network audio.
5. Add scenes, schema migration, aliases, undo/redo, tray mute/scene actions, and accessibility/keyboard coverage.
6. Build the LAN/mobile companion and register it as a normal source.
7. Add VST3/AU, MIDI/Stream Deck, performance telemetry, CI hardware tests, and signed installers.

## Definition of Done

- A microphone and every active speaker output can be selected as either a source or destination where the platform supports it.
- Real virtual endpoints appear in the operating system and in third-party applications.
- Multiple sources can be mixed into one or more independent outputs with stable level control.
- Sample-rate and channel mismatches are handled without clicks or drift.
- DSP, mute, volume, and scene changes apply while audio is running.
- Meters show real signal levels and diagnostics identify silence, clipping, dropouts, and missing devices.
- Device unplug/replug and application restart do not leave orphaned streams.
- Presets restore routes by stable identity and fail gracefully when hardware is unavailable.
- File, network, and mobile sources are either fully implemented or not advertised in the UI.
- Frontend, backend, platform integration, and hardware smoke tests pass for each supported platform.
