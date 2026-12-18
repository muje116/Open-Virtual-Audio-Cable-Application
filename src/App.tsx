import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Settings, Mic, Volume2, Radio, Smartphone, LayoutGrid, Save, RefreshCw, FileAudio } from "lucide-react";
import { RoutingMatrix } from "./components/RoutingMatrix";
import { VuMeter } from "./components/VuMeter";
import { DeviceList } from "./components/DeviceList";
import { FxChain } from "./components/FxChain";
import { Presets } from "./components/Presets";
import { dbfsToMeterPercent } from "./utils/audioMetrics";

interface Device {
  id: string;
  name: string;
  deviceType: string;
  sampleRate: number;
  channels: number;
}

interface BackendDevice {
  id: string;
  name: string;
  deviceType?: string;
  device_type?: string;
  sampleRate?: number;
  sample_rate?: number;
  channels: number;
}

interface Route {
  inputId: string;
  outputId: string;
  volume: number;
  muted: boolean;
  solo: boolean;
  pan: number;
}

interface BackendRoute {
  inputId?: string;
  outputId?: string;
  input_id?: string;
  output_id?: string;
  volume: number;
  muted: boolean;
  solo?: boolean;
  pan?: number;
}

interface DspSettings {
  gain: number;
  noise_gate_enabled: boolean;
  noise_gate_threshold: number;
  eq_bands: number[];
  compressor_enabled: boolean;
  compressor_threshold: number;
  compressor_ratio: number;
  compressor_attack: number;
  compressor_release: number;
}

interface RouteSignalActivity {
  key: string;
  input_id: string;
  output_id: string;
  packets: number;
  samples: number;
  last_activity_ms: number;
  peak_db: number;
  rms_db: number;
  clipped_samples: number;
}

interface RuntimeDiagnostics {
  active_capture_sources: string[];
  active_output_streams: string[];
  route_signal_activity: RouteSignalActivity[];
}

interface VirtualDriverStatus {
  installed: boolean;
  endpoints: string[];
  platform: string;
  message: string;
}

interface AppConfig {
  buffer_size: number;
  sample_rate: number;
  default_preset: string | null;
  start_minimized: boolean;
  theme: string;
}

interface AudioStatus {
  sample_rate: number;
  buffer_size: number;
  active_routes: number;
  estimated_latency_ms: number;
}

const formatLastUpdated = (ms: number) => {
  if (!ms) return "never";
  return new Date(ms).toLocaleTimeString();
};

function App() {
  const [activeTab, setActiveTab] = useState("dashboard");
  const [inputDevices, setInputDevices] = useState<Device[]>([]);
  const [outputDevices, setOutputDevices] = useState<Device[]>([]);
  const [routes, setRoutes] = useState<Route[]>([]);
  const [selectedInput, setSelectedInput] = useState<string | null>(null);
  const [selectedOutput, setSelectedOutput] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [backendAvailable, setBackendAvailable] = useState(false);
  const [presetNames, setPresetNames] = useState<string[]>([]);
  const [dspSettings, setDspSettings] = useState<Record<string, DspSettings>>({});
  const [diagnostics, setDiagnostics] = useState<RuntimeDiagnostics | null>(null);
  const [diagnosticsUpdatedAt, setDiagnosticsUpdatedAt] = useState<number>(0);
  const [staleThresholdSec, setStaleThresholdSec] = useState<number>(5);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [audioStatus, setAudioStatus] = useState<AudioStatus | null>(null);
  const [virtualDriverStatus, setVirtualDriverStatus] = useState<VirtualDriverStatus | null>(null);
  const [selectedFxRoute, setSelectedFxRoute] = useState<string | null>(null);
  const [toast, setToast] = useState<{ type: "success" | "error"; message: string } | null>(null);
  const defaultPresetLoaded = useRef(false);

  const notify = useCallback((type: "success" | "error", message: string) => {
    setToast({ type, message });
    window.setTimeout(() => setToast(null), 2800);
  }, []);

  const loadDevices = useCallback(async () => {
    try {
      const devices = await invoke<BackendDevice[]>("get_audio_devices");
      setBackendAvailable(true);
      const mapped: Device[] = devices.map((d) => ({
        id: d.id,
        name: d.name,
        deviceType: d.deviceType ?? d.device_type ?? "Unknown",
        sampleRate: d.sampleRate ?? d.sample_rate ?? 48000,
        channels: d.channels,
      }));
      const inputs = mapped.filter(
        (d) =>
          d.deviceType.includes("Microphone") ||
          d.deviceType.includes("SpeakerLoopback") ||
          d.deviceType.includes("Network") ||
          d.deviceType.includes("AudioFile") ||
          d.id.startsWith("loopback_")
      );
      const outputs = mapped.filter(
        (d) =>
          d.deviceType.includes("SpeakerOutput") ||
          d.deviceType.includes("SystemAudio") ||
          d.deviceType.includes("Virtual") ||
          d.id.startsWith("out_")
      );
      setInputDevices(inputs);
      setOutputDevices(outputs);
    } catch (error) {
      setBackendAvailable(false);
      console.error("Failed to load devices:", error);
      setInputDevices([
        { id: "mic_1", name: "Default Microphone", deviceType: "Microphone", sampleRate: 48000, channels: 2 },
        { id: "loopback_default", name: "System Speaker Loopback", deviceType: "SpeakerLoopback", sampleRate: 48000, channels: 2 },
      ]);
      setOutputDevices([
        { id: "out_1", name: "Default Speakers", deviceType: "SpeakerOutput", sampleRate: 48000, channels: 2 },
      ]);
    } finally {
      setIsLoading(false);
    }
  }, []);

  const loadRoutes = useCallback(async () => {
    try {
      const backendRoutes = await invoke<BackendRoute[]>("get_routes");
      setRoutes(
        backendRoutes.map((r) => ({
          inputId: r.inputId ?? r.input_id ?? "",
          outputId: r.outputId ?? r.output_id ?? "",
          volume: r.volume,
          muted: r.muted,
          solo: r.solo ?? false,
          pan: r.pan ?? 0,
        }))
      );
    } catch (error) {
      console.error("Failed to load routes:", error);
      notify("error", "Failed to load routes");
    }
  }, [notify]);

  const loadStatus = useCallback(async () => {
    try {
      const s = await invoke<AudioStatus>("get_audio_status");
      setAudioStatus(s);
    } catch {
      // Status not available in mock mode
    }
  }, []);

  const loadVirtualDriverStatus = useCallback(async () => {
    try {
      const status = await invoke<VirtualDriverStatus>("get_virtual_driver_status");
      setVirtualDriverStatus(status);
    } catch {
      // Driver status is unavailable in mock mode.
    }
  }, []);

  const loadConfig = useCallback(async () => {
    try {
      const cfg = await invoke<AppConfig>("get_config");
      setConfig(cfg);
    } catch {
      // Config not available in mock mode
    }
  }, []);

  const loadPresets = useCallback(async () => {
    try {
      const names = await invoke<string[]>("get_presets");
      setPresetNames(names);
    } catch (error) {
      console.error("Failed to load presets:", error);
      notify("error", "Failed to load presets");
    }
  }, [notify]);

  const loadDspSettings = useCallback(async (deviceId: string) => {
    try {
      const settings = await invoke<DspSettings>("get_device_dsp", { deviceId });
      setDspSettings((prev) => ({ ...prev, [deviceId]: settings }));
    } catch {
      // No DSP config yet — that's fine
    }
  }, []);

  useEffect(() => {
    loadDevices();
    loadRoutes();
    loadPresets();
    loadConfig();
    loadStatus();
    loadVirtualDriverStatus();
  }, [loadDevices, loadRoutes, loadPresets, loadConfig, loadStatus, loadVirtualDriverStatus]);

  useEffect(() => {
    const id = window.setInterval(() => {
      void loadDevices();
      void loadStatus();
      void loadVirtualDriverStatus();
    }, 4000);
    return () => window.clearInterval(id);
  }, [loadDevices, loadStatus, loadVirtualDriverStatus]);

  useEffect(() => {
    if (routes.length > 0) {
      loadDspSettings(routes[0].inputId);
    }
  }, [routes, loadDspSettings]);

  const resolvedTheme = config?.theme === "system"
    ? (window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark")
    : config?.theme ?? "dark";

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", resolvedTheme);
  }, [resolvedTheme]);

  useEffect(() => {
    let alive = true;
    const tick = async () => {
      try {
        const d = await invoke<RuntimeDiagnostics>("get_runtime_diagnostics");
        if (alive) {
          setDiagnostics(d);
          setDiagnosticsUpdatedAt(Date.now());
        }
      } catch {
        // ignore transient diagnostics errors
      }
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  const handleRouteToggle = async (inputId: string, outputId: string) => {
    const existingRoute = routes.find((r) => r.inputId === inputId && r.outputId === outputId);
    if (existingRoute) {
      try {
        await invoke("remove_route", { inputId, outputId });
        setRoutes(routes.filter((r) => r !== existingRoute));
      } catch (error) {
        console.error("Failed to remove route:", error);
        await loadRoutes();
        notify("error", `Could not confirm route removal: ${String(error)}`);
      }
    } else {
      try {
        await invoke("set_route", {
          inputId,
          outputId,
          volume: 100,
          muted: false,
          pan: 0,
        });
        setRoutes([...routes, { inputId, outputId, volume: 100, muted: false, solo: false, pan: 0 }]);
      } catch (error) {
        console.error("Failed to set route:", error);
        await loadRoutes();
        notify("error", `Route state refreshed; capture may not have started: ${String(error)}`);
      }
    }
  };

  const handleVolumeChange = async (inputId: string, outputId: string, volume: number) => {
    const previousRoutes = routes;
    setRoutes(
      routes.map((r) =>
        r.inputId === inputId && r.outputId === outputId ? { ...r, volume } : r
      )
    );
    try {
      await invoke("set_volume", { inputId, outputId, volume });
    } catch (error) {
      console.error("Failed to set volume:", error);
      setRoutes(previousRoutes);
      notify("error", "Failed to update volume");
    }
  };

  const handleMuteToggle = async (inputId: string, outputId: string) => {
    const route = routes.find((r) => r.inputId === inputId && r.outputId === outputId);
    if (!route) return;
    const newMuted = !route.muted;
    const previousRoutes = routes;
    setRoutes(
      routes.map((r) =>
        r.inputId === inputId && r.outputId === outputId ? { ...r, muted: newMuted } : r
      )
    );
    try {
      await invoke("set_mute", { inputId, outputId, muted: newMuted });
    } catch (error) {
      console.error("Failed to set mute:", error);
      setRoutes(previousRoutes);
      notify("error", "Failed to update mute");
    }
  };

  const handleSoloToggle = async (inputId: string, outputId: string) => {
    const route = routes.find((r) => r.inputId === inputId && r.outputId === outputId);
    if (!route) return;
    const solo = !route.solo;
    setRoutes(
      routes.map((r) =>
        r.inputId === inputId && r.outputId === outputId ? { ...r, solo } : r
      )
    );
    try {
      await invoke("set_solo", { inputId, outputId, solo });
    } catch (error) {
      console.error("Failed to set solo:", error);
      setRoutes(
        routes.map((r) =>
          r.inputId === inputId && r.outputId === outputId ? { ...r, solo: route.solo } : r
        )
      );
      notify("error", "Failed to update solo");
    }
  };

  const handlePanChange = async (inputId: string, outputId: string, pan: number) => {
    const previousRoutes = routes;
    setRoutes(
      routes.map((r) =>
        r.inputId === inputId && r.outputId === outputId ? { ...r, pan } : r
      )
    );
    try {
      await invoke("set_pan", { inputId, outputId, pan });
    } catch (error) {
      console.error("Failed to set pan:", error);
      setRoutes(previousRoutes);
      notify("error", "Failed to update pan");
    }
  };

  const handleAddAudioFile = async () => {
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Audio files", extensions: ["wav", "mp3", "flac", "ogg", "m4a", "aiff"] }],
      });
      if (typeof selected !== "string") return;
      await invoke("add_audio_file", { path: selected });
      await loadDevices();
      notify("success", "Audio file added as an input source");
    } catch (error) {
      console.error("Failed to add audio file:", error);
      notify("error", "Failed to add audio file");
    }
  };

  const handleRemoveAudioFile = async (deviceId: string) => {
    try {
      await invoke("remove_audio_file", { deviceId });
      await loadDevices();
      notify("success", "Audio file removed");
    } catch (error) {
      console.error("Failed to remove audio file:", error);
      notify("error", "Failed to remove audio file");
    }
  };

  const handleSavePreset = async (name: string) => {
    try {
      await invoke("save_preset", { name });
      await loadPresets();
      notify("success", `Preset saved: ${name}`);
    } catch (error) {
      console.error("Failed to save preset:", error);
      notify("error", "Failed to save preset");
    }
  };

  const handleLoadPreset = async (name: string) => {
    try {
      const preset = await invoke<{ name: string; routes: BackendRoute[] }>("load_preset", { name });
      setRoutes(
        preset.routes.map((r) => ({
          inputId: r.inputId ?? r.input_id ?? "",
          outputId: r.outputId ?? r.output_id ?? "",
          volume: r.volume,
          muted: r.muted,
          solo: r.solo ?? false,
          pan: r.pan ?? 0,
        }))
      );
      await loadDevices();
      notify("success", `Preset loaded: ${name}`);
    } catch (error) {
      console.error("Failed to load preset:", error);
      await loadRoutes();
      notify("error", "Preset may have restored partially; refreshed route state");
    }
  };

  useEffect(() => {
    const preset = config?.default_preset;
    if (!preset || defaultPresetLoaded.current) return;
    defaultPresetLoaded.current = true;
    void handleLoadPreset(preset);
  }, [config]);

  const handleDeletePreset = async (name: string) => {
    try {
      await invoke("delete_preset", { name });
      await loadPresets();
      notify("success", `Preset deleted: ${name}`);
    } catch (error) {
      console.error("Failed to delete preset:", error);
      notify("error", "Failed to delete preset");
    }
  };

  const handleExportPreset = async (name: string) => {
    try {
      const presetJson = await invoke<string>("export_preset", { name });
      const blob = new Blob([presetJson], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${name}.json`;
      a.click();
      URL.revokeObjectURL(url);
      notify("success", `Preset exported: ${name}`);
    } catch (error) {
      console.error("Failed to export preset:", error);
      notify("error", "Failed to export preset");
    }
  };

  const handleImportPreset = async (file: File) => {
    try {
      const presetJson = await file.text();
      const name = await invoke<string>("import_preset", { presetJson });
      await loadPresets();
      notify("success", `Preset imported: ${name}`);
    } catch (error) {
      console.error("Failed to import preset:", error);
      notify("error", "Failed to import preset");
    }
  };

  const handleDspChange = async (deviceId: string, settings: DspSettings) => {
    setDspSettings((prev) => ({ ...prev, [deviceId]: settings }));
    try {
      await invoke("set_device_dsp", { deviceId, settings });
    } catch (error) {
      console.error("Failed to set DSP:", error);
      notify("error", "Failed to apply DSP settings");
    }
  };

  const persistConfig = async (next: AppConfig) => {
    const previous = config;
    setConfig(next);
    try {
      await invoke("update_config", { config: next });
    } catch (error) {
      setConfig(previous);
      console.error("Failed to update settings:", error);
      notify("error", "Could not save settings");
    }
  };

  const handleAddRoute = () => {
    if (inputDevices.length > 0 && outputDevices.length > 0) {
      const inputId = selectedInput || inputDevices[0].id;
      const outputId = selectedOutput || outputDevices[0].id;
      handleRouteToggle(inputId, outputId);
    }
  };

  const toggleAllRoutesMute = useCallback(async () => {
    if (routes.length === 0) return;
    const nextMuted = routes.some((route) => !route.muted);
    setRoutes((current) => current.map((route) => ({ ...route, muted: nextMuted })));
    const results = await Promise.allSettled(
      routes.map((route) => invoke("set_mute", {
        inputId: route.inputId,
        outputId: route.outputId,
        muted: nextMuted,
      }))
    );
    if (results.some((result) => result.status === "rejected")) {
      await loadRoutes();
      notify("error", "Some routes could not be updated; refreshed route state");
    }
  }, [routes, loadRoutes, notify]);

  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const editingText = target?.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target?.tagName ?? "");
      if (!editingText && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "m") {
        e.preventDefault();
        void toggleAllRoutesMute();
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [toggleAllRoutesMute]);

  const loopbackActive = routes.some((r) => r.inputId.startsWith("loopback_"));
  const availableDeviceIds = new Set([...inputDevices, ...outputDevices].map((device) => device.id));
  const unavailableRoutes = routes.filter(
    (route) => !availableDeviceIds.has(route.inputId) || !availableDeviceIds.has(route.outputId)
  );

  return (
    <div className="min-h-screen bg-gray-900 text-white">
      <header className="bg-gray-800 border-b border-gray-700 px-6 py-4">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-3">
            <Radio className="w-8 h-8 text-primary-500" />
            <h1 className="text-2xl font-bold">Virtual Audio Cable</h1>
            {loopbackActive && (
              <span className="px-2 py-1 text-xs rounded-md bg-emerald-700/70 border border-emerald-400/50 text-emerald-100">
                Loopback Active
              </span>
            )}
          </div>
          <nav className="flex gap-2">
            <button
              onClick={() => setActiveTab("dashboard")}
              className={`px-4 py-2 rounded-lg flex items-center gap-2 transition-colors ${
                activeTab === "dashboard"
                  ? "bg-primary-600 text-white"
                  : "bg-gray-700 hover:bg-gray-600"
              }`}
            >
              <LayoutGrid className="w-4 h-4" />
              Dashboard
            </button>
            <button
              onClick={() => setActiveTab("devices")}
              className={`px-4 py-2 rounded-lg flex items-center gap-2 transition-colors ${
                activeTab === "devices"
                  ? "bg-primary-600 text-white"
                  : "bg-gray-700 hover:bg-gray-600"
              }`}
            >
              <Mic className="w-4 h-4" />
              Devices
            </button>
            <button
              onClick={() => setActiveTab("fx")}
              className={`px-4 py-2 rounded-lg flex items-center gap-2 transition-colors ${
                activeTab === "fx"
                  ? "bg-primary-600 text-white"
                  : "bg-gray-700 hover:bg-gray-600"
              }`}
            >
              <Volume2 className="w-4 h-4" />
              FX Chain
            </button>
            <button
              onClick={() => setActiveTab("presets")}
              className={`px-4 py-2 rounded-lg flex items-center gap-2 transition-colors ${
                activeTab === "presets"
                  ? "bg-primary-600 text-white"
                  : "bg-gray-700 hover:bg-gray-600"
              }`}
            >
              <Save className="w-4 h-4" />
              Presets
            </button>
            <button
              onClick={() => setActiveTab("mobile")}
              className={`px-4 py-2 rounded-lg flex items-center gap-2 transition-colors ${
                activeTab === "mobile"
                  ? "bg-primary-600 text-white"
                  : "bg-gray-700 hover:bg-gray-600"
              }`}
            >
              <Smartphone className="w-4 h-4" />
              Mobile
            </button>
            <button
              onClick={() => setActiveTab("settings")}
              className={`px-4 py-2 rounded-lg flex items-center gap-2 transition-colors ${
                activeTab === "settings"
                  ? "bg-primary-600 text-white"
                  : "bg-gray-700 hover:bg-gray-600"
              }`}
            >
              <Settings className="w-4 h-4" />
              Settings
            </button>
          </nav>
        </div>
      </header>

      <main className="p-6">
        {!isLoading && !backendAvailable && (
          <div role="status" className="mb-5 rounded-xl border border-amber-400/30 bg-amber-400/10 px-4 py-3 text-sm text-amber-200">
            Preview mode: sample devices are mock data because the desktop backend is unavailable. Audio, presets, and settings will not persist.
          </div>
        )}
        {activeTab === "dashboard" && (
          <div className="space-y-6">
            {isLoading ? (
              <div className="text-center py-12 text-gray-400">Loading devices...</div>
            ) : (
              <>
                {unavailableRoutes.length > 0 && (
                  <div className="rounded-lg border border-amber-500/50 bg-amber-500/10 p-4">
                    <div className="flex items-start justify-between gap-4">
                      <div>
                        <div className="font-medium text-amber-200">Unavailable route detected</div>
                        <div className="mt-1 text-sm text-gray-300">
                          Reconnect the device and refresh, or remove the affected route.
                        </div>
                      </div>
                      <span className="shrink-0 text-sm text-amber-200">{unavailableRoutes.length}</span>
                    </div>
                    <div className="mt-3 space-y-2">
                      {unavailableRoutes.map((route) => (
                        <div key={`${route.inputId}:${route.outputId}`} className="flex items-center justify-between gap-3 text-sm">
                          <span className="truncate text-gray-300">{route.inputId} → {route.outputId}</span>
                          <button
                            type="button"
                            onClick={() => void handleRouteToggle(route.inputId, route.outputId)}
                            className="shrink-0 rounded bg-gray-700 px-3 py-1 text-xs hover:bg-gray-600"
                          >
                            Remove route
                          </button>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
                <RoutingMatrix
                  inputs={inputDevices}
                  outputs={outputDevices}
                  routes={routes}
                  onRouteToggle={handleRouteToggle}
                  onVolumeChange={handleVolumeChange}
                  onMuteToggle={handleMuteToggle}
                  onSoloToggle={handleSoloToggle}
                  onPanChange={handlePanChange}
                  onAddRoute={handleAddRoute}
                />

                <div className="grid grid-cols-3 gap-6">
                  <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
                    <h3 className="text-lg font-semibold mb-3">Input Levels</h3>
                    <div className="space-y-4">
                      {inputDevices.map((device) => {
                        const routeActivity = (diagnostics?.route_signal_activity ?? [])
                          .filter((r) => r.input_id === device.id);
                        const recent = routeActivity.filter(
                          (r) => Date.now() - r.last_activity_ms < staleThresholdSec * 1000
                        );
                        const peakDb = recent.length > 0
                          ? recent.reduce((level, r) => Math.max(level, r.peak_db), -120)
                          : -120;
                        const level = dbfsToMeterPercent(peakDb);
                        return <VuMeter key={device.id} level={level} db={peakDb} label={device.name} />;
                      })}
                    </div>
                  </div>

                  <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
                    <h3 className="text-lg font-semibold mb-3">Output Levels</h3>
                    <div className="space-y-4">
                      {outputDevices.map((device) => {
                        const routeActivity = (diagnostics?.route_signal_activity ?? [])
                          .filter((r) => r.output_id === device.id);
                        const recent = routeActivity.filter(
                          (r) => Date.now() - r.last_activity_ms < staleThresholdSec * 1000
                        );
                        const peakDb = recent.length > 0
                          ? recent.reduce((level, r) => Math.max(level, r.peak_db), -120)
                          : -120;
                        const level = dbfsToMeterPercent(peakDb);
                        return <VuMeter key={device.id} level={level} db={peakDb} label={device.name} />;
                      })}
                    </div>
                  </div>

                  <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
                    <h3 className="text-lg font-semibold mb-3">Status</h3>
                    <div className="space-y-2 text-sm text-gray-400">
                      <div className="flex justify-between">
                        <span>Latency (est.):</span>
                        <span className="text-white">{audioStatus?.estimated_latency_ms.toFixed(1) ?? "—"} ms</span>
                      </div>
                      <div className="flex justify-between">
                        <span>Sample Rate:</span>
                        <span className="text-white">{audioStatus?.sample_rate ?? "—"} Hz</span>
                      </div>
                      <div className="flex justify-between">
                        <span>Buffer Size:</span>
                        <span className="text-white">{audioStatus?.buffer_size ?? "—"} samples</span>
                      </div>
                      <div className="flex justify-between">
                        <span>Active Routes:</span>
                        <span className="text-white">{routes.length}</span>
                      </div>
                    </div>
                  </div>
                </div>

                <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
                  <div className="flex items-center justify-between mb-3">
                    <h3 className="text-lg font-semibold">Diagnostics</h3>
                    <span className="text-xs text-gray-400">
                      Last updated: {formatLastUpdated(diagnosticsUpdatedAt)}
                    </span>
                  </div>
                  <div className="grid grid-cols-3 gap-6 text-sm">
                    <div>
                      <div className="text-gray-400 mb-2">Active Capture Sources</div>
                      <div className="space-y-1 text-white">
                        {(diagnostics?.active_capture_sources ?? []).length === 0 ? (
                          <div className="text-gray-500">None</div>
                        ) : (
                          diagnostics?.active_capture_sources.map((s) => <div key={s}>{s}</div>)
                        )}
                      </div>
                    </div>
                    <div>
                      <div className="text-gray-400 mb-2">Active Output Streams</div>
                      <div className="space-y-1 text-white">
                        {(diagnostics?.active_output_streams ?? []).length === 0 ? (
                          <div className="text-gray-500">None</div>
                        ) : (
                          diagnostics?.active_output_streams.map((s) => <div key={s}>{s}</div>)
                        )}
                      </div>
                    </div>
                    <div>
                      <div className="text-gray-400 mb-2">Per-route Signal Activity</div>
                      <div className="space-y-2 max-h-40 overflow-auto pr-1">
                        {(diagnostics?.route_signal_activity ?? []).length === 0 ? (
                          <div className="text-gray-500">No activity yet</div>
                        ) : (
                          diagnostics?.route_signal_activity.slice(0, 8).map((r) => {
                            const ageSec = Math.max(0, Math.floor((Date.now() - r.last_activity_ms) / 1000));
                            const isStale = ageSec >= staleThresholdSec;
                            const isNoSignal = r.packets === 0 || r.samples === 0;
                            return (
                            <div
                              key={r.key}
                              className={`rounded border p-2 ${
                                isNoSignal
                                  ? "border-red-500/70 bg-red-500/10"
                                  : isStale
                                  ? "border-amber-500/70 bg-amber-500/10"
                                  : "border-gray-700"
                              }`}
                            >
                              <div className="text-white">{r.input_id} → {r.output_id}</div>
                              <div className="text-gray-400">
                                peak: {r.peak_db.toFixed(1)} dB · RMS: {r.rms_db.toFixed(1)} dB · clipped: {r.clipped_samples}
                              </div>
                              <div className={`${isNoSignal ? "text-red-300" : isStale ? "text-amber-300" : "text-gray-500"}`}>
                                {isNoSignal
                                  ? "No signal"
                                  : isStale
                                  ? `Stale (${ageSec}s ago)`
                                  : "Active"}
                              </div>
                            </div>
                            );
                          })
                        )}
                      </div>
                    </div>
                  </div>
                </div>
              </>
            )}
          </div>
        )}

        {activeTab === "devices" && (
          <div className="space-y-6">
            <div className="flex items-center justify-between">
              <div>
                <h2 className="text-xl font-semibold">Devices</h2>
                <p className="text-sm text-gray-400">Refresh after connecting or disconnecting audio hardware.</p>
              </div>
              <button
                onClick={async () => {
                  await loadDevices();
                  await loadVirtualDriverStatus();
                }}
                className="flex items-center gap-2 px-4 py-2 bg-gray-700 hover:bg-gray-600 rounded-lg transition-colors"
              >
                <RefreshCw className="w-4 h-4" />
                Refresh devices
              </button>
            </div>
            {virtualDriverStatus && (
              <div className={`rounded-xl border p-4 ${
                virtualDriverStatus.installed
                  ? "border-emerald-500/50 bg-emerald-500/10"
                  : "border-amber-500/50 bg-amber-500/10"
              }`}>
                <div className="flex items-start justify-between gap-4">
                  <div>
                    <div className="font-medium">
                      {virtualDriverStatus.installed ? "Virtual audio driver detected" : "Virtual audio driver required"}
                    </div>
                    <div className="mt-1 text-sm text-gray-300">{virtualDriverStatus.message}</div>
                    <div className="mt-2 text-xs text-gray-400">Platform backend: {virtualDriverStatus.platform}</div>
                  </div>
                  <button
                    onClick={async () => {
                      await loadDevices();
                      await loadVirtualDriverStatus();
                    }}
                    className="shrink-0 rounded-lg bg-gray-700 px-3 py-2 text-sm hover:bg-gray-600"
                  >
                    Recheck
                  </button>
                </div>
                {virtualDriverStatus.endpoints.length > 0 && (
                  <div className="mt-3 text-xs text-emerald-200">
                    Available: {virtualDriverStatus.endpoints.join(", ")}
                  </div>
                )}
              </div>
            )}
            <div className="grid grid-cols-2 gap-6">
              <DeviceList
                devices={inputDevices}
                title="Input Devices"
                selectedDevice={selectedInput}
                onSelectDevice={setSelectedInput}
                onRemoveDevice={handleRemoveAudioFile}
              />
              <DeviceList
                devices={outputDevices}
                title="Output Devices"
                selectedDevice={selectedOutput}
                onSelectDevice={setSelectedOutput}
              />
            </div>
            <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
              <div className="flex items-center justify-between gap-4">
                <div>
                  <h3 className="text-lg font-semibold">File input</h3>
                  <p className="text-sm text-gray-400">Add a WAV, MP3, FLAC, OGG, M4A, or AIFF file as a looped input source.</p>
                </div>
                <button
                  onClick={handleAddAudioFile}
                  className="flex items-center gap-2 px-4 py-2 bg-primary-600 hover:bg-primary-700 rounded-lg transition-colors"
                >
                  <FileAudio className="w-4 h-4" />
                  Add audio file
                </button>
              </div>
            </div>
            <div className="rounded-xl border border-gray-700 bg-gray-800 p-6">
              <h3 className="text-lg font-semibold mb-2">Virtual endpoints</h3>
              <p className="text-sm text-gray-400">
                VAC routes to real virtual endpoints installed in the operating system. Install VB-Cable,
                BlackHole, or a PipeWire virtual sink, then refresh this page to use it. VAC cannot create a
                kernel or CoreAudio driver from the application alone.
              </p>
            </div>
          </div>
        )}

        {activeTab === "fx" && (
          <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
            <h2 className="text-xl font-semibold mb-4">FX Chain Editor</h2>
            {routes.length > 0 ? (
              <div className="space-y-4">
                <div>
                  <label className="block text-sm font-medium text-gray-300 mb-2">Select Route</label>
                  <select
                    value={selectedFxRoute ?? routes[0].inputId}
                    onChange={(e) => {
                      setSelectedFxRoute(e.target.value);
                      loadDspSettings(e.target.value);
                    }}
                    className="w-full px-4 py-2 bg-gray-700 rounded-lg border border-gray-600 focus:border-primary-500 focus:outline-none"
                  >
                    {routes.map((r) => (
                      <option key={`${r.inputId}-${r.outputId}`} value={r.inputId}>
                        {r.inputId} → {r.outputId}
                      </option>
                    ))}
                  </select>
                </div>
                <FxChain
                  routeId={selectedFxRoute ?? routes[0].inputId}
                  onDspChange={(settings) => handleDspChange(selectedFxRoute ?? routes[0].inputId, settings)}
                  initialSettings={dspSettings[selectedFxRoute ?? routes[0].inputId]}
                />
              </div>
            ) : (
              <p className="text-gray-400">Create a route first to configure its FX chain.</p>
            )}
          </div>
        )}

        {activeTab === "presets" && (
          <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
            <Presets
              presets={presetNames}
              onSave={handleSavePreset}
              onLoad={handleLoadPreset}
              onDelete={handleDeletePreset}
              onExport={handleExportPreset}
              onImport={handleImportPreset}
            />
          </div>
        )}

        {activeTab === "mobile" && (
          <div className="bg-gray-800 rounded-xl p-6 border border-gray-700">
            <h2 className="text-xl font-semibold mb-4">Mobile Companion</h2>
            <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 p-6">
              <p className="font-medium text-amber-200">Mobile pairing is not available in this build.</p>
              <p className="mt-2 text-sm text-gray-300">
                A companion client and authenticated local-network audio protocol are required before pairing
                can be enabled.
              </p>
            </div>
          </div>
        )}

        {activeTab === "settings" && (
          <div className="bg-gray-800 rounded-xl p-6 border border-gray-700 max-w-2xl">
            <h2 className="text-xl font-semibold mb-4">Settings</h2>
            <div className="space-y-6">
              <div>
                <label className="block text-sm font-medium text-gray-300 mb-2">Buffer Size</label>
                <select
                  value={config?.buffer_size ?? 512}
                  onChange={async (e) => {
                    const next = { ...config!, buffer_size: parseInt(e.target.value, 10) };
                    await persistConfig(next);
                  }}
                  className="w-full px-4 py-2 bg-gray-700 rounded-lg border border-gray-600 focus:border-primary-500 focus:outline-none"
                >
                  <option value={64}>64 samples (lowest latency)</option>
                  <option value={128}>128 samples</option>
                  <option value={256}>256 samples</option>
                  <option value={512}>512 samples (recommended)</option>
                  <option value={1024}>1024 samples</option>
                  <option value={2048}>2048 samples (highest stability)</option>
                </select>
              </div>
              <div>
                <label className="block text-sm font-medium text-gray-300 mb-2">Sample Rate</label>
                <select
                  value={config?.sample_rate ?? 48000}
                  onChange={async (e) => {
                    const next = { ...config!, sample_rate: parseInt(e.target.value, 10) };
                    await persistConfig(next);
                  }}
                  className="w-full px-4 py-2 bg-gray-700 rounded-lg border border-gray-600 focus:border-primary-500 focus:outline-none"
                >
                  <option value={44100}>44.1 kHz</option>
                  <option value={48000}>48 kHz</option>
                  <option value={96000}>96 kHz</option>
                </select>
              </div>
              <div>
                <label className="block text-sm font-medium text-gray-300 mb-2">Default Preset</label>
                <select
                  value={config?.default_preset ?? ""}
                  onChange={async (e) => {
                    const next = { ...config!, default_preset: e.target.value || null };
                    await persistConfig(next);
                  }}
                  className="w-full px-4 py-2 bg-gray-700 rounded-lg border border-gray-600 focus:border-primary-500 focus:outline-none"
                >
                  <option value="">None</option>
                  {presetNames.map((preset) => <option key={preset} value={preset}>{preset}</option>)}
                </select>
              </div>
              <div>
                <label className="block text-sm font-medium text-gray-300 mb-2">Theme</label>
                <select
                  value={config?.theme ?? "dark"}
                  onChange={async (e) => {
                    const next = { ...config!, theme: e.target.value };
                    await persistConfig(next);
                  }}
                  className="w-full px-4 py-2 bg-gray-700 rounded-lg border border-gray-600 focus:border-primary-500 focus:outline-none"
                >
                  <option value="dark">Dark</option>
                  <option value="light">Light</option>
                  <option value="system">System</option>
                </select>
              </div>
              <div>
                <label className="block text-sm font-medium text-gray-300 mb-2">Diagnostics Stale Threshold</label>
                <select
                  value={staleThresholdSec}
                  onChange={(e) => setStaleThresholdSec(parseInt(e.target.value, 10))}
                  className="w-full px-4 py-2 bg-gray-700 rounded-lg border border-gray-600 focus:border-primary-500 focus:outline-none"
                >
                  <option value={3}>3 seconds</option>
                  <option value={5}>5 seconds</option>
                  <option value={10}>10 seconds</option>
                </select>
              </div>
              <div className="flex items-center justify-between">
                <div>
                  <label className="block text-sm font-medium text-gray-300">Start Minimized</label>
                  <p className="text-xs text-gray-400">Launch application in system tray</p>
                </div>
                <button
                  onClick={async () => {
                    const next = { ...config!, start_minimized: !config?.start_minimized };
                    await persistConfig(next);
                  }}
                  className={`w-12 h-6 rounded-full relative transition-colors ${
                    config?.start_minimized ? "bg-primary-600" : "bg-gray-600"
                  }`}
                >
                  <div className={`w-5 h-5 bg-white rounded-full absolute top-0.5 transition-all ${
                    config?.start_minimized ? "left-[26px]" : "left-0.5"
                  }`} />
                </button>
              </div>
            </div>
          </div>
        )}
      </main>

      {toast && (
        <div className="fixed right-5 top-5 z-50">
          <div
            className={`px-4 py-3 rounded-lg border shadow-lg ${
              toast.type === "success"
                ? "bg-emerald-600/95 border-emerald-400 text-white"
                : "bg-red-600/95 border-red-400 text-white"
            }`}
          >
            {toast.message}
          </div>
        </div>
      )}
    </div>
  );
}

export default App;
