use crate::dsp::DspSettings;
use crate::InnerState;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use tauri::State;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct VirtualDriverStatus {
    pub installed: bool,
    pub endpoints: Vec<String>,
    pub platform: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    pub input_id: String,
    pub output_id: String,
    pub volume: f32,
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub pan: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub routes: Vec<Route>,
    pub dsp_settings: HashMap<String, DspSettings>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsResponse {
    pub active_capture_sources: Vec<String>,
    pub active_output_streams: Vec<String>,
    pub route_signal_activity: Vec<RouteSignalActivity>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RouteSignalActivity {
    pub key: String,
    pub input_id: String,
    pub output_id: String,
    pub packets: u64,
    pub samples: u64,
    pub last_activity_ms: u64,
    pub peak_db: f32,
    pub rms_db: f32,
    pub clipped_samples: u64,
}

fn preset_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("vac").join("presets");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn timestamp() -> String {
    chrono_now()
}

fn chrono_now() -> String {
    // Simple UTC timestamp without pulling in chrono crate
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    let days = secs / 86400;
    let time = secs % 86400;
    let hours = time / 3600;
    let minutes = (time % 3600) / 60;
    let seconds = time % 60;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        1970 + (days / 365),
        1,
        1,
        hours,
        minutes,
        seconds
    )
}

fn convert_route(r: &crate::routing::Route) -> Route {
    Route {
        input_id: r.input_id.clone(),
        output_id: r.output_id.clone(),
        volume: r.volume * 100.0,
        muted: r.muted,
        solo: r.solo,
        pan: r.pan,
    }
}

fn convert_routes(routes: &[crate::routing::Route]) -> Vec<Route> {
    routes.iter().map(convert_route).collect()
}

fn find_route_id(inner: &InnerState, input_id: &str, output_id: &str) -> Option<String> {
    inner
        .routing_matrix
        .get_all_routes()
        .iter()
        .find(|r| r.input_id == input_id && r.output_id == output_id)
        .map(|r| r.id.clone())
}

#[tauri::command]
pub async fn get_audio_devices(
    state: State<'_, crate::AppState>,
) -> Result<Vec<AudioDeviceInfo>, String> {
    let inner = state.inner().0.lock().await;

    let mut devices = Vec::new();

    if let Ok(inputs) = inner.audio_engine.get_input_devices() {
        for d in inputs {
            devices.push(AudioDeviceInfo {
                id: d.id,
                name: d.name,
                device_type: format!("{:?}", d.device_type),
                sample_rate: d.sample_rate,
                channels: d.channels,
            });
        }
    }

    if let Ok(outputs) = inner.audio_engine.get_output_devices() {
        for d in outputs {
            devices.push(AudioDeviceInfo {
                id: d.id,
                name: d.name,
                device_type: format!("{:?}", d.device_type),
                sample_rate: d.sample_rate,
                channels: d.channels,
            });
        }
    }

    // Device enumeration is also the recovery boundary for unplug/replug events.
    // CPAL reports a failed stream asynchronously, so a subsequent inventory scan
    // attempts to reopen any route whose capture thread has exited.
    let routes = inner.routing_matrix.get_all_routes();
    let _ = inner.audio_engine.sync_routes(routes.clone());
    let input_ids = routes
        .into_iter()
        .map(|route| route.input_id)
        .collect::<HashSet<_>>();
    for input_id in input_ids {
        if let Err(error) = inner.audio_engine.start_capture(input_id).await {
            eprintln!("audio route recovery skipped: {}", error);
        }
    }

    Ok(devices)
}

#[tauri::command]
pub async fn get_virtual_driver_status(
    state: State<'_, crate::AppState>,
) -> Result<VirtualDriverStatus, String> {
    let inner = state.inner().0.lock().await;
    let endpoints = inner.audio_engine.get_virtual_output_names();
    let platform = if cfg!(target_os = "windows") {
        "Windows/WASAPI".to_string()
    } else if cfg!(target_os = "macos") {
        "macOS/CoreAudio".to_string()
    } else if cfg!(target_os = "linux") {
        "Linux/PipeWire".to_string()
    } else {
        "Unsupported platform".to_string()
    };
    let message = if endpoints.is_empty() {
        "No driver-backed virtual output was detected. Install VB-Cable, BlackHole, or a PipeWire virtual sink, then refresh devices.".to_string()
    } else {
        "Driver-backed virtual outputs are available for routing.".to_string()
    };
    Ok(VirtualDriverStatus {
        installed: !endpoints.is_empty(),
        endpoints,
        platform,
        message,
    })
}

#[tauri::command]
pub async fn start_audio_capture(
    device_id: String,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let inner = state.inner().0.lock().await;
    inner
        .audio_engine
        .start_capture(device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_audio_capture(
    device_id: String,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let inner = state.inner().0.lock().await;
    inner
        .audio_engine
        .stop_capture(device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_audio_file(
    path: String,
    state: State<'_, crate::AppState>,
) -> Result<AudioDeviceInfo, String> {
    let inner = state.inner().0.lock().await;
    let device = inner
        .audio_engine
        .add_audio_file(path)
        .map_err(|e| e.to_string())?;
    Ok(AudioDeviceInfo {
        id: device.id,
        name: device.name,
        device_type: format!("{:?}", device.device_type),
        sample_rate: device.sample_rate,
        channels: device.channels,
    })
}

#[tauri::command]
pub async fn remove_audio_file(
    device_id: String,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let inner = state.inner().0.lock().await;
    inner
        .audio_engine
        .remove_audio_file(&device_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_route(
    input_id: String,
    output_id: String,
    volume: f32,
    muted: bool,
    pan: Option<f32>,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    if !inner.audio_engine.input_device_exists(&input_id) {
        return Err(format!("Input device is unavailable: {}", input_id));
    }
    if !inner.audio_engine.output_device_exists(&output_id) {
        return Err(format!("Output device is unavailable: {}", output_id));
    }

    let input_id_copy = input_id.clone();
    let route_was_new = inner
        .routing_matrix
        .find_route(&input_id, &output_id)
        .is_none();
    let mut route = inner
        .routing_matrix
        .find_route(&input_id, &output_id)
        .unwrap_or_else(|| {
            inner
                .routing_matrix
                .add_route(input_id.clone(), output_id.clone())
        });
    route.volume = (volume / 100.0).clamp(0.0, 1.0);
    route.muted = muted;
    if let Some(pan) = pan {
        route.pan = pan.clamp(-1.0, 1.0);
    }
    inner
        .routing_matrix
        .update_route(route)
        .map_err(|e| e.to_string())?;
    let all_routes = inner.routing_matrix.get_all_routes();
    inner
        .audio_engine
        .sync_routes(all_routes)
        .map_err(|e| e.to_string())?;
    if let Err(error) = inner.audio_engine.start_capture(input_id_copy).await {
        if route_was_new {
            if let Some(route_id) = find_route_id(&inner, &input_id, &output_id) {
                inner.routing_matrix.remove_route(&route_id);
            }
            let _ = inner
                .audio_engine
                .sync_routes(inner.routing_matrix.get_all_routes());
        }
        return Err(error.to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn remove_route(
    input_id: String,
    output_id: String,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    if let Some(route_id) = find_route_id(&inner, &input_id, &output_id) {
        inner.routing_matrix.remove_route(&route_id);
    }
    let all_routes = inner.routing_matrix.get_all_routes();
    inner
        .audio_engine
        .sync_routes(all_routes)
        .map_err(|e| e.to_string())?;

    let has_input_routes = inner
        .routing_matrix
        .get_all_routes()
        .iter()
        .any(|r| r.input_id == input_id);
    if !has_input_routes {
        let _ = inner.audio_engine.stop_capture(input_id).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn get_routes(state: State<'_, crate::AppState>) -> Result<Vec<Route>, String> {
    let inner = state.inner().0.lock().await;
    let routes = inner.routing_matrix.get_all_routes();
    Ok(convert_routes(&routes))
}

#[tauri::command]
pub async fn set_volume(
    input_id: String,
    output_id: String,
    volume: f32,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    if let Some(route_id) = find_route_id(&inner, &input_id, &output_id) {
        if let Some(route) = inner.routing_matrix.get_route(&route_id) {
            let mut r = route.clone();
            r.volume = (volume / 100.0).clamp(0.0, 1.0);
            inner
                .routing_matrix
                .update_route(r)
                .map_err(|e| e.to_string())?;
        }
    }
    let all_routes = inner.routing_matrix.get_all_routes();
    inner
        .audio_engine
        .sync_routes(all_routes)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn set_mute(
    input_id: String,
    output_id: String,
    muted: bool,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    if let Some(route_id) = find_route_id(&inner, &input_id, &output_id) {
        if let Some(route) = inner.routing_matrix.get_route(&route_id) {
            let mut r = route.clone();
            r.muted = muted;
            inner
                .routing_matrix
                .update_route(r)
                .map_err(|e| e.to_string())?;
        }
    }
    let all_routes = inner.routing_matrix.get_all_routes();
    inner
        .audio_engine
        .sync_routes(all_routes)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn set_pan(
    input_id: String,
    output_id: String,
    pan: f32,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    if let Some(route_id) = find_route_id(&inner, &input_id, &output_id) {
        if let Some(route) = inner.routing_matrix.get_route(&route_id) {
            let mut updated = route.clone();
            updated.pan = pan.clamp(-1.0, 1.0);
            inner
                .routing_matrix
                .update_route(updated)
                .map_err(|e| e.to_string())?;
        }
    }
    let all_routes = inner.routing_matrix.get_all_routes();
    inner
        .audio_engine
        .sync_routes(all_routes)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn set_solo(
    input_id: String,
    output_id: String,
    solo: bool,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    if let Some(route_id) = find_route_id(&inner, &input_id, &output_id) {
        if let Some(route) = inner.routing_matrix.get_route(&route_id) {
            let mut updated = route.clone();
            updated.solo = solo;
            inner
                .routing_matrix
                .update_route(updated)
                .map_err(|e| e.to_string())?;
        }
    }
    inner
        .audio_engine
        .sync_routes(inner.routing_matrix.get_all_routes())
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn set_device_dsp(
    device_id: String,
    settings: DspSettings,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let inner = state.inner().0.lock().await;
    inner
        .audio_engine
        .set_device_dsp(&device_id, settings)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_device_dsp(
    device_id: String,
    state: State<'_, crate::AppState>,
) -> Result<DspSettings, String> {
    let inner = state.inner().0.lock().await;
    inner
        .audio_engine
        .get_device_dsp(&device_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_preset(name: String, state: State<'_, crate::AppState>) -> Result<(), String> {
    let inner = state.inner().0.lock().await;

    let routes = convert_routes(&inner.routing_matrix.get_all_routes());

    let dsp_settings: HashMap<String, DspSettings> = inner
        .audio_engine
        .get_all_dsp_settings()
        .map_err(|e| e.to_string())?;

    let preset = Preset {
        name: name.clone(),
        routes,
        dsp_settings,
        created_at: timestamp(),
    };

    let path = preset_dir().join(format!("{}.json", sanitize_filename(&name)));
    let json = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn load_preset(
    name: String,
    state: State<'_, crate::AppState>,
) -> Result<Preset, String> {
    let path = preset_dir().join(format!("{}.json", sanitize_filename(&name)));
    let json = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let preset: Preset = serde_json::from_str(&json).map_err(|e| e.to_string())?;

    // Restore into state
    let mut inner = state.inner().0.lock().await;
    inner.routing_matrix.clear();

    for (device_id, settings) in &preset.dsp_settings {
        inner
            .audio_engine
            .set_device_dsp(device_id, settings.clone())
            .map_err(|e| e.to_string())?;
    }

    for r in &preset.routes {
        let mut route = inner
            .routing_matrix
            .add_route(r.input_id.clone(), r.output_id.clone());
        route.volume = r.volume / 100.0;
        route.muted = r.muted;
        route.solo = r.solo;
        route.pan = r.pan;
        inner
            .routing_matrix
            .update_route(route)
            .map_err(|e| e.to_string())?;
    }
    let all_routes = inner.routing_matrix.get_all_routes();
    inner
        .audio_engine
        .sync_routes(all_routes)
        .map_err(|e| e.to_string())?;

    let input_ids = inner
        .routing_matrix
        .get_all_routes()
        .into_iter()
        .map(|route| route.input_id)
        .collect::<HashSet<_>>();
    for input_id in input_ids {
        if let Err(error) = inner.audio_engine.start_capture(input_id).await {
            eprintln!("preset input unavailable: {}", error);
        }
    }

    Ok(preset)
}

#[tauri::command]
pub async fn get_presets() -> Result<Vec<String>, String> {
    let dir = preset_dir();
    let mut presets = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.ends_with(".json") {
                    presets.push(name.trim_end_matches(".json").to_string());
                }
            }
        }
    }
    presets.sort();
    Ok(presets)
}

#[tauri::command]
pub async fn delete_preset(name: String) -> Result<(), String> {
    let path = preset_dir().join(format!("{}.json", sanitize_filename(&name)));
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn export_preset(name: String) -> Result<String, String> {
    let path = preset_dir().join(format!("{}.json", sanitize_filename(&name)));
    fs::read_to_string(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_preset(preset_json: String) -> Result<String, String> {
    let preset: Preset = serde_json::from_str(&preset_json).map_err(|e| e.to_string())?;
    let path = preset_dir().join(format!("{}.json", sanitize_filename(&preset.name)));
    let json = serde_json::to_string_pretty(&preset).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(preset.name)
}

#[tauri::command]
pub async fn get_runtime_diagnostics(
    state: State<'_, crate::AppState>,
) -> Result<DiagnosticsResponse, String> {
    let inner = state.inner().0.lock().await;
    let d = inner.audio_engine.get_runtime_diagnostics();
    Ok(DiagnosticsResponse {
        active_capture_sources: d.active_capture_sources,
        active_output_streams: d.active_output_streams,
        route_signal_activity: d
            .route_signal_activity
            .into_iter()
            .map(|s| RouteSignalActivity {
                key: s.key,
                input_id: s.input_id,
                output_id: s.output_id,
                packets: s.packets,
                samples: s.samples,
                last_activity_ms: s.last_activity_ms,
                peak_db: s.peak_db,
                rms_db: s.rms_db,
                clipped_samples: s.clipped_samples,
            })
            .collect(),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioStatus {
    pub sample_rate: u32,
    pub buffer_size: u32,
    pub active_routes: usize,
    pub estimated_latency_ms: f64,
}

#[tauri::command]
pub async fn get_audio_status(state: State<'_, crate::AppState>) -> Result<AudioStatus, String> {
    let inner = state.inner().0.lock().await;
    let sr = inner.app_config.sample_rate;
    let bs = inner.app_config.buffer_size;
    let routes = inner.routing_matrix.get_all_routes();
    let latency = (bs as f64 / sr as f64) * 2000.0;
    Ok(AudioStatus {
        sample_rate: sr,
        buffer_size: bs,
        active_routes: routes.len(),
        estimated_latency_ms: latency,
    })
}

#[tauri::command]
pub async fn get_config(
    state: State<'_, crate::AppState>,
) -> Result<crate::config::AppConfig, String> {
    let inner = state.inner().0.lock().await;
    Ok(inner.app_config.clone())
}

#[tauri::command]
pub async fn update_config(
    config: crate::config::AppConfig,
    state: State<'_, crate::AppState>,
) -> Result<(), String> {
    let mut inner = state.inner().0.lock().await;
    inner
        .audio_engine
        .reconfigure(config.sample_rate, config.buffer_size)
        .await
        .map_err(|e| e.to_string())?;
    config.save().map_err(|e| e.to_string())?;
    inner.app_config = config;
    Ok(())
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
