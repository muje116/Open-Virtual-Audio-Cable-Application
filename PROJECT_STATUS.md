# Virtual Audio Cable - Project Status

## Current Status

The core desktop routing path is operational on the current development branch. The native backend now enumerates real devices, captures Windows speaker loopback, mixes routes into physical or installed virtual outputs, applies live DSP, reports actual meters, and persists routes/presets. See `IMPLEMENTATION_PLAN.md` for the current product roadmap and remaining professional features.

### ✅ Completed (Frontend + Project Structure)

**Frontend UI (React + TypeScript + Tailwind CSS)**
- Main application with tab-based navigation
- Dashboard with routing matrix
- Device manager for input/output selection
- FX Chain editor (gain, noise gate, EQ, compressor)
- Preset management system
- Mobile companion status screen (pairing is disabled until a real protocol exists)
- Settings configuration panel
- Real-time VU meters
- Responsive dark theme

**Components Created**
- `App.tsx` - Main application component
- `RoutingMatrix.tsx` - N×M routing grid with volume/mute/solo/pan controls
- `VuMeter.tsx` - Audio level visualization
- `DeviceList.tsx` - Audio device selection interface
- `FxChain.tsx` - Per-channel DSP configuration
- `Presets.tsx` - Save/load routing configurations

**Backend Structure (Rust + Tauri v2)**
- `main.rs` - Application entry point
- `audio.rs` - Audio capture, loopback, mixing, conversion, metering, and output lifecycle
- `commands.rs` - Tauri IPC command handlers
- `config.rs` - Configuration management
- `devices.rs` - Installed virtual-device detection and legacy device metadata
- `dsp.rs` - Live gain, gate, EQ, and compressor processing
- `routing.rs` - Routing matrix logic

**Documentation**
- `README.md` - Project overview and usage
- `INSTALL.md` - Installation guide
- `DRIVER_INSTALL.md` - Driver installation instructions
- `ARCHITECTURE.md` - System architecture documentation

### ⏳ Pending (Advanced product work)

**Audio Backend (Rust)**
- Native hotplug notifications and identity-aware route reconciliation (periodic rescan/recovery is implemented)
- Independent Monitor/Stream/Voice/VOD mix buses
- Application/session capture, recording, soundboard, and authenticated network audio
- Platform-specific virtual endpoint installation/repair packages

**Mobile Companion (Flutter)**
- Flutter project setup
- Audio capture from phone microphone
- WebRTC/UDP streaming to desktop
- mDNS/Bonjour discovery
- QR code pairing

**CI/CD**
- GitHub Actions workflows
- Cross-platform build scripts
- Automated testing

## Running the Application

### Prerequisites

**Rust must be installed** to build the full application:
```powershell
# Download and run rustup-init.exe from https://rustup.rs/
```

**Install Node dependencies** (already done):
```powershell
pnpm install
```

### Development Mode

```powershell
pnpm tauri:dev
```

This will:
1. Compile the Rust backend
2. Start the React dev server
3. Launch the Tauri application window

### Browser-only Fallback

When the React frontend is opened without the Tauri runtime, it uses a clearly separated fallback mode:
- All UI components render correctly
- Routing matrix works with fallback devices
- Tabs navigate properly
- Settings panel displays options
- Presets UI is functional

When Tauri commands are unavailable, the fallback is useful for UI exploration only; it does not provide audio capture or routing.

## Next Steps

### Immediate Development Requirements

1. **Install Rust if building from source**
   - Download from https://rustup.rs/
   - Run `rustup-init.exe`
   - Restart terminal

2. **Install Platform-Specific Dependencies**
   - Windows: Visual Studio Build Tools
   - macOS: Xcode Command Line Tools
   - Linux: libwebkit2gtk and other dependencies (see INSTALL.md)

3. **Install Virtual Audio Driver**
   - macOS: BlackHole (see DRIVER_INSTALL.md)
   - Windows: VB-Cable (see DRIVER_INSTALL.md)
   - Linux: PipeWire/PulseAudio (usually pre-installed)

4. **Run the Application**
   ```powershell
   pnpm tauri:dev
   ```

### Development Priorities

1. **Professional mixer workflows**
   - Add independent Monitor, Stream, Voice, and VOD buses
   - Add per-bus masters, ducking, recording, and source grouping

2. **Additional source types**
   - Add application/session capture, authenticated network audio, soundboard transport, and mobile pairing

3. **Release quality**
   - Add native hotplug notifications, device repair guidance, CI hardware coverage, performance telemetry, and signed installers

## File Structure

```
d:/Projects/VAC/
├── src/                          # Frontend (React + TypeScript)
│   ├── components/               # UI components
│   │   ├── RoutingMatrix.tsx
│   │   ├── VuMeter.tsx
│   │   ├── DeviceList.tsx
│   │   ├── FxChain.tsx
│   │   └── Presets.tsx
│   ├── App.tsx                   # Main app component
│   ├── main.tsx                  # React entry point
│   └── index.css                 # Tailwind styles
├── src-tauri/                    # Backend (Rust)
│   ├── src/
│   │   ├── main.rs               # Entry point
│   │   ├── audio.rs              # Audio capture, loopback, mixing, DSP, and metering
│   │   ├── commands.rs           # IPC commands
│   │   ├── config.rs             # Configuration
│   │   ├── devices.rs            # Device management
│   │   ├── dsp.rs                # Stateful DSP pipeline
│   │   └── routing.rs            # Routing logic
│   ├── Cargo.toml                # Rust dependencies
│   ├── tauri.conf.json           # Tauri config
│   └── icons/                    # App icons (placeholder)
├── package.json                  # Node dependencies
├── tsconfig.json                 # TypeScript config
├── vite.config.ts                # Vite config
├── tailwind.config.js            # Tailwind config
├── README.md                     # Project overview
├── INSTALL.md                    # Installation guide
├── DRIVER_INSTALL.md             # Driver installation
├── ARCHITECTURE.md               # Architecture docs
└── .gitignore
```

## Technology Stack

### Desktop
- **Framework**: Tauri v2
- **Frontend**: React 18 + TypeScript + Tailwind CSS
- **Backend**: Rust
- **Audio**: cpal (cross-platform), dasp (DSP), rubato (resampling)
- **Build**: Vite

### Mobile (Future)
- **Framework**: Flutter
- **Audio**: flutter_sound + platform channels
- **Streaming**: WebRTC/UDP

## Known Limitations

1. **Rust Required for Builds**: Release builds require Rust; packaged installers run without a local toolchain
2. **Driver Installation**: Virtual audio drivers must be installed separately
3. **Browser-only fallback**: Without the Rust backend, fallback data is non-functional for audio
4. **External virtual driver required**: VAC detects and routes to installed virtual endpoints but does not install a signed kernel/CoreAudio/PipeWire driver itself
5. **No Mobile Companion**: the UI remains a status surface until a companion protocol/client is implemented
6. **No application/session capture**: only OS-enumerated devices, Windows speaker loopback, and local audio files are available sources

## Performance Targets

- **Latency**: < 10ms end-to-end (desktop)
- **CPU**: < 3% idle, < 8% under load
- **Buffer Size**: 64-2048 samples (configurable)
- **Startup**: < 2 seconds to tray-ready

## Testing

Once Rust is installed:
```powershell
# Run development server
pnpm tauri:dev

# Test audio capture
# 1. Select input device in Devices tab
# 2. Create route to virtual output
# 3. Check VU meters for activity
# 4. Test in other applications (Zoom, Audition, etc.)
```

## Contributing

This is a complex audio application requiring:
- Audio engineering knowledge
- Cross-platform driver development
- Real-time DSP implementation
- Network programming (for mobile companion)

Contributions welcome in:
- Platform-specific driver code
- DSP algorithms
- UI/UX improvements
- Documentation
- Testing

## License

[License to be determined]
