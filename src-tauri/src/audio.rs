use crate::dsp::{DspPipeline, DspSettings};
use crate::routing::Route as RoutingRoute;
use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, Host, Sample, SampleFormat, SampleRate, SizedSample, StreamConfig,
    SupportedBufferSize, SupportedStreamConfig,
};
use crossbeam_channel::{bounded, Receiver, Sender};
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use std::ffi::OsString;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStringExt;
#[cfg(target_os = "windows")]
use windows::Win32::Devices::Properties;
#[cfg(target_os = "windows")]
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, StructuredStorage, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Variant::VT_LPWSTR;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::default::{get_codecs, get_probe};

const LOOPBACK_DEFAULT_ID: &str = "loopback_default";

#[derive(Debug, Clone)]
pub struct AudioSource {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone)]
struct FileSource {
    id: String,
    name: String,
    path: String,
    sample_rate: u32,
    channels: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DeviceType {
    Microphone,
    SystemAudio,
    SpeakerOutput,
    SpeakerLoopback,
    Virtual,
    AudioFile,
    NetworkStream,
}

struct CaptureHandle {
    thread_handle: thread::JoinHandle<()>,
    stop_signal: Arc<AtomicBool>,
}

struct OutputHandle {
    sender: Sender<(String, Vec<f32>)>,
    stop_signal: Arc<AtomicBool>,
    sample_rate: u32,
    channels: u16,
}

#[derive(Clone)]
struct AudioPacket {
    input_id: String,
    samples: Vec<f32>,
    sample_rate: u32,
    channels: u16,
}

#[derive(Clone, Copy)]
struct RuntimeAudioConfig {
    sample_rate: u32,
    buffer_size: u32,
}

impl Default for RuntimeAudioConfig {
    fn default() -> Self {
        RuntimeAudioConfig {
            sample_rate: 48_000,
            buffer_size: 512,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_ids_do_not_depend_on_enumeration_order() {
        assert_eq!(
            stable_device_id("out", "Speakers"),
            stable_device_id("out", "Speakers")
        );
        assert_ne!(
            stable_device_id("out", "Speakers"),
            stable_device_id("out", "Headset")
        );
    }

    #[test]
    fn channel_mapping_converts_mono_to_stereo() {
        let mapped = map_channels(&[0.25, -0.5], 1, 2);
        assert_eq!(mapped, vec![0.25, 0.25, -0.5, -0.5]);
    }

    #[test]
    fn channel_mapping_downmixes_stereo_to_mono() {
        let mapped = map_channels(&[1.0, -1.0, 0.5, 0.5], 2, 1);
        assert_eq!(mapped, vec![0.0, 0.5]);
    }

    #[test]
    fn conversion_resamples_and_preserves_signal_shape() {
        let converted = convert_audio(&[0.0, 1.0, 0.0, -1.0], 2, 1, 4, 1);
        assert_eq!(converted.len(), 8);
        assert!(converted.iter().any(|sample| *sample > 0.5));
        assert!(converted.iter().any(|sample| *sample < -0.5));
    }

    #[test]
    fn signal_stats_report_peak_rms_and_clipping() {
        let (peak, rms, clipped) = signal_stats(&[0.5, -1.0, 0.0, 1.0]);
        assert!((peak - 0.0).abs() < 0.001);
        assert!(rms < 0.0);
        assert_eq!(clipped, 2);
    }

    #[test]
    fn pan_moves_stereo_energy_to_the_selected_side() {
        let mut samples = vec![1.0, 1.0];
        apply_pan(&mut samples, 2, -1.0);
        assert!((samples[0] - 1.0).abs() < 0.001);
        assert!(samples[1].abs() < 0.001);
    }

    #[test]
    fn soft_limiter_prevents_overs() {
        let limited = soft_limit(4.0);
        assert!(limited.is_finite());
        assert!(limited < 1.0);
        assert!(limited > 0.85);
    }
}

#[derive(Clone)]
struct RouteRuntime {
    input_id: String,
    output_id: String,
    volume: f32,
    muted: bool,
    solo: bool,
    pan: f32,
}

#[derive(Clone, serde::Serialize)]
pub struct RouteSignalStats {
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

#[derive(Clone, serde::Serialize)]
pub struct RuntimeDiagnostics {
    pub active_capture_sources: Vec<String>,
    pub active_output_streams: Vec<String>,
    pub route_signal_activity: Vec<RouteSignalStats>,
}

pub struct AudioEngine {
    host: Host,
    active_captures: Arc<Mutex<HashMap<String, CaptureHandle>>>,
    active_outputs: Arc<Mutex<HashMap<String, OutputHandle>>>,
    routes: Arc<RwLock<Vec<RouteRuntime>>>,
    audio_sender: Sender<AudioPacket>,
    dsp_configs: Arc<RwLock<HashMap<String, DspSettings>>>,
    route_stats: Arc<RwLock<HashMap<String, RouteSignalStats>>>,
    runtime_config: Arc<RwLock<RuntimeAudioConfig>>,
    file_sources: Arc<RwLock<HashMap<String, FileSource>>>,
}

fn stable_device_id(prefix: &str, name: &str) -> String {
    let mut hash = 2_166_136_261u32;
    for byte in name.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    format!("{}_{}", prefix, format!("{:08x}", hash))
}

fn looks_like_virtual_device(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase();
    [
        "vb-cable",
        "vb audio",
        "virtual cable",
        "blackhole",
        "vac",
        "pipewire",
        "null sink",
        "virtual",
    ]
    .iter()
    .any(|marker| normalized.contains(marker))
}

fn db_from_linear(value: f32) -> f32 {
    if value <= 0.000001 {
        -120.0
    } else {
        (20.0 * value.log10()).max(-120.0)
    }
}

fn signal_stats(samples: &[f32]) -> (f32, f32, u64) {
    if samples.is_empty() {
        return (-120.0, -120.0, 0);
    }

    let mut peak = 0.0f32;
    let mut sum = 0.0f64;
    let mut clipped = 0u64;
    for sample in samples {
        let magnitude = sample.abs();
        peak = peak.max(magnitude);
        sum += f64::from(*sample) * f64::from(*sample);
        if magnitude >= 0.999 {
            clipped = clipped.saturating_add(1);
        }
    }

    let rms = (sum / samples.len() as f64).sqrt() as f32;
    (db_from_linear(peak), db_from_linear(rms), clipped)
}

fn map_channels(samples: &[f32], source_channels: usize, target_channels: usize) -> Vec<f32> {
    if source_channels == 0 || target_channels == 0 {
        return Vec::new();
    }

    let frames = samples.len() / source_channels;
    let mut mapped = vec![0.0; frames * target_channels];
    for frame in 0..frames {
        for target_channel in 0..target_channels {
            let value = if source_channels == target_channels {
                samples[frame * source_channels + target_channel]
            } else if source_channels == 1 {
                samples[frame * source_channels]
            } else if target_channels == 1 {
                let mut sum = 0.0;
                for source_channel in 0..source_channels {
                    sum += samples[frame * source_channels + source_channel];
                }
                sum / source_channels as f32
            } else {
                let source_channel = target_channel.min(source_channels - 1);
                samples[frame * source_channels + source_channel]
            };
            mapped[frame * target_channels + target_channel] = value;
        }
    }
    mapped
}

fn apply_pan(samples: &mut [f32], channels: u16, pan: f32) {
    let channels = channels as usize;
    if channels < 2 || samples.is_empty() || pan.abs() < f32::EPSILON {
        return;
    }

    let pan = pan.clamp(-1.0, 1.0);
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let left_gain = angle.cos();
    let right_gain = angle.sin();
    for frame in samples.chunks_exact_mut(channels) {
        frame[0] *= left_gain;
        frame[1] *= right_gain;
    }
}

fn soft_limit(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let magnitude = sample.abs();
    if magnitude <= 0.85 {
        return sample;
    }

    let limited = 0.85 + (0.999 - 0.85) * ((magnitude - 0.85) / 0.15).tanh();
    sample.signum() * limited
}

fn convert_audio(
    samples: &[f32],
    source_rate: u32,
    source_channels: u16,
    target_rate: u32,
    target_channels: u16,
) -> Vec<f32> {
    let source_channels = source_channels as usize;
    let target_channels = target_channels as usize;
    if source_channels == 0 || target_channels == 0 || samples.is_empty() {
        return Vec::new();
    }

    let mapped = map_channels(samples, source_channels, target_channels);
    if source_rate == target_rate {
        return mapped;
    }

    let source_frames = mapped.len() / target_channels;
    if source_frames == 0 {
        return Vec::new();
    }
    let target_frames = ((source_frames as u64 * target_rate as u64)
        .saturating_add(source_rate as u64 - 1)
        / source_rate as u64) as usize;
    let mut resampled = vec![0.0; target_frames * target_channels];
    let ratio = source_rate as f64 / target_rate as f64;

    for target_frame in 0..target_frames {
        let position = target_frame as f64 * ratio;
        let left = position.floor() as usize;
        let right = (left + 1).min(source_frames - 1);
        let fraction = (position - left as f64) as f32;
        for channel in 0..target_channels {
            let left_sample = mapped[left * target_channels + channel];
            let right_sample = mapped[right * target_channels + channel];
            resampled[target_frame * target_channels + channel] =
                left_sample + (right_sample - left_sample) * fraction;
        }
    }

    resampled
}

fn configure_stream(
    supported: SupportedStreamConfig,
    requested_buffer_size: u32,
) -> (SampleFormat, StreamConfig) {
    let sample_format = supported.sample_format();
    let mut config = supported.config();
    if let SupportedBufferSize::Range { min, max } = *supported.buffer_size() {
        if requested_buffer_size >= min && requested_buffer_size <= max {
            config.buffer_size = BufferSize::Fixed(requested_buffer_size);
        }
    }
    (sample_format, config)
}

fn probe_audio_file(path: &str) -> Result<(u32, u16)> {
    let file = std::fs::File::open(path)?;
    let mut hint = Hint::new();
    if let Some(extension) = Path::new(path).extension().and_then(|value| value.to_str()) {
        hint.with_extension(extension);
    }
    let source = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let probed = get_probe().format(
        &hint,
        source,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;
    let track = probed
        .format
        .default_track()
        .ok_or_else(|| anyhow::anyhow!("Audio file does not contain a default track"))?;
    Ok((
        track.codec_params.sample_rate.unwrap_or(48_000),
        track
            .codec_params
            .channels
            .map(|channels| channels.count())
            .unwrap_or(2) as u16,
    ))
}

fn select_input_config(
    device: &Device,
    requested_sample_rate: u32,
    requested_buffer_size: u32,
) -> Result<(SampleFormat, StreamConfig)> {
    let requested = SampleRate(requested_sample_rate);
    let mut candidates = device
        .supported_input_configs()
        .map(|configs| configs.collect::<Vec<_>>())
        .unwrap_or_default();
    candidates.sort_by_key(|config| {
        (
            config.channels() != 2,
            config.sample_format() != SampleFormat::F32,
        )
    });
    if let Some(config) = candidates
        .into_iter()
        .find_map(|range| range.try_with_sample_rate(requested))
    {
        return Ok(configure_stream(config, requested_buffer_size));
    }
    Ok(configure_stream(
        device.default_input_config()?,
        requested_buffer_size,
    ))
}

fn select_output_config(
    device: &Device,
    requested_sample_rate: u32,
    requested_buffer_size: u32,
) -> Result<(SampleFormat, StreamConfig)> {
    let requested = SampleRate(requested_sample_rate);
    let mut candidates = device
        .supported_output_configs()
        .map(|configs| configs.collect::<Vec<_>>())
        .unwrap_or_default();
    candidates.sort_by_key(|config| {
        (
            config.channels() != 2,
            config.sample_format() != SampleFormat::F32,
        )
    });
    if let Some(config) = candidates
        .into_iter()
        .find_map(|range| range.try_with_sample_rate(requested))
    {
        return Ok(configure_stream(config, requested_buffer_size));
    }
    Ok(configure_stream(
        device.default_output_config()?,
        requested_buffer_size,
    ))
}

#[cfg(target_os = "windows")]
unsafe fn wasapi_device_name(device: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    let property_store = device.OpenPropertyStore(STGM_READ).ok()?;
    let mut property_value = property_store
        .GetValue(&Properties::DEVPKEY_Device_FriendlyName as *const _ as *const _)
        .ok()?;
    let prop_variant = &property_value.as_raw().Anonymous.Anonymous;
    if prop_variant.vt != VT_LPWSTR.0 {
        let _ = StructuredStorage::PropVariantClear(&mut property_value);
        return None;
    }

    let ptr_utf16 = *(&prop_variant.Anonymous as *const _ as *const *const u16);
    if ptr_utf16.is_null() {
        let _ = StructuredStorage::PropVariantClear(&mut property_value);
        return None;
    }

    let mut len = 0usize;
    while *ptr_utf16.add(len) != 0 {
        len += 1;
    }
    let name = OsString::from_wide(std::slice::from_raw_parts(ptr_utf16, len))
        .to_string_lossy()
        .into_owned();
    let _ = StructuredStorage::PropVariantClear(&mut property_value);
    Some(name)
}

#[cfg(target_os = "windows")]
unsafe fn wasapi_device_id(device: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    let id = device.GetId().ok()?;
    if id.0.is_null() {
        return None;
    }

    let mut len = 0usize;
    while *id.0.add(len) != 0 {
        len += 1;
    }
    let value = OsString::from_wide(std::slice::from_raw_parts(id.0, len))
        .to_string_lossy()
        .into_owned();
    CoTaskMemFree(Some(id.0 as _));
    Some(value)
}

#[cfg(target_os = "windows")]
unsafe fn wasapi_endpoint_inventory(data_flow: EDataFlow) -> Vec<(String, String)> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let enumerator: IMMDeviceEnumerator =
        match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            Ok(enumerator) => enumerator,
            Err(_) => return Vec::new(),
        };
    let collection = match enumerator.EnumAudioEndpoints(data_flow, DEVICE_STATE_ACTIVE) {
        Ok(collection) => collection,
        Err(_) => return Vec::new(),
    };
    let count = match collection.GetCount() {
        Ok(count) => count,
        Err(_) => return Vec::new(),
    };

    let mut endpoints = Vec::new();
    for index in 0..count {
        let Ok(device) = collection.Item(index) else {
            continue;
        };
        let (Some(name), Some(id)) = (wasapi_device_name(&device), wasapi_device_id(&device))
        else {
            continue;
        };
        endpoints.push((name, id));
    }
    endpoints
}

#[cfg(target_os = "windows")]
fn stable_device_id_for_name(prefix: &str, name: &str) -> String {
    let data_flow = if prefix == "mic" { eCapture } else { eRender };
    let endpoint_id = unsafe {
        wasapi_endpoint_inventory(data_flow)
            .into_iter()
            .find(|(friendly_name, _)| friendly_name == name)
            .map(|(_, id)| id)
    };
    stable_device_id(prefix, endpoint_id.as_deref().unwrap_or(name))
}

#[cfg(not(target_os = "windows"))]
fn stable_device_id_for_name(prefix: &str, name: &str) -> String {
    stable_device_id(prefix, name)
}

impl AudioEngine {
    pub async fn new() -> Self {
        let host = cpal::default_host();
        let (audio_sender, audio_receiver) = bounded::<AudioPacket>(1024);

        let engine = AudioEngine {
            host,
            active_captures: Arc::new(Mutex::new(HashMap::new())),
            active_outputs: Arc::new(Mutex::new(HashMap::new())),
            routes: Arc::new(RwLock::new(Vec::new())),
            audio_sender,
            dsp_configs: Arc::new(RwLock::new(HashMap::new())),
            route_stats: Arc::new(RwLock::new(HashMap::new())),
            runtime_config: Arc::new(RwLock::new(RuntimeAudioConfig::default())),
            file_sources: Arc::new(RwLock::new(HashMap::new())),
        };

        engine.start_router_worker(audio_receiver);
        engine
    }

    pub fn get_input_devices(&self) -> Result<Vec<AudioSource>> {
        let mut devices = Vec::new();

        if let Ok(input_devices) = self.host.input_devices() {
            for device in input_devices {
                if let (Ok(name), Ok(default_config)) =
                    (device.name(), device.default_input_config())
                {
                    devices.push(AudioSource {
                        id: stable_device_id_for_name("mic", &name),
                        name: name.clone(),
                        device_type: DeviceType::Microphone,
                        sample_rate: default_config.sample_rate().0,
                        channels: default_config.channels(),
                    });
                }
            }
        }

        for source in self.file_sources.read().values() {
            devices.push(AudioSource {
                id: source.id.clone(),
                name: source.name.clone(),
                device_type: DeviceType::AudioFile,
                sample_rate: source.sample_rate,
                channels: source.channels,
            });
        }

        #[cfg(target_os = "windows")]
        {
            devices.push(AudioSource {
                id: LOOPBACK_DEFAULT_ID.to_string(),
                name: "System Speaker Loopback (Default Output)".to_string(),
                device_type: DeviceType::SpeakerLoopback,
                sample_rate: 48000,
                channels: 2,
            });

            if let Ok(output_devices) = self.host.output_devices() {
                for device in output_devices {
                    if let (Ok(name), Ok(default_config)) =
                        (device.name(), device.default_output_config())
                    {
                        devices.push(AudioSource {
                            id: stable_device_id_for_name("loopback", &name),
                            name: format!("Speaker Loopback: {}", name),
                            device_type: DeviceType::SpeakerLoopback,
                            sample_rate: default_config.sample_rate().0,
                            channels: default_config.channels(),
                        });
                    }
                }
            }
        }

        Ok(devices)
    }

    pub fn get_output_devices(&self) -> Result<Vec<AudioSource>> {
        let mut devices = Vec::new();

        if let Ok(output_devices) = self.host.output_devices() {
            for device in output_devices {
                if let (Ok(name), Ok(default_config)) =
                    (device.name(), device.default_output_config())
                {
                    devices.push(AudioSource {
                        id: stable_device_id_for_name("out", &name),
                        name: name.clone(),
                        device_type: if looks_like_virtual_device(&name) {
                            DeviceType::Virtual
                        } else {
                            DeviceType::SpeakerOutput
                        },
                        sample_rate: default_config.sample_rate().0,
                        channels: default_config.channels(),
                    });
                }
            }
        }

        Ok(devices)
    }

    pub fn get_virtual_output_names(&self) -> Vec<String> {
        self.get_output_devices()
            .unwrap_or_default()
            .into_iter()
            .filter(|device| device.device_type == DeviceType::Virtual)
            .map(|device| device.name)
            .collect()
    }

    pub fn input_device_exists(&self, device_id: &str) -> bool {
        self.get_input_devices()
            .map(|devices| devices.iter().any(|device| device.id == device_id))
            .unwrap_or(false)
    }

    pub fn output_device_exists(&self, device_id: &str) -> bool {
        self.get_output_devices()
            .map(|devices| devices.iter().any(|device| device.id == device_id))
            .unwrap_or(false)
    }

    pub fn sync_routes(&self, routes: Vec<RoutingRoute>) -> Result<()> {
        let mapped = routes
            .into_iter()
            .map(|r| RouteRuntime {
                input_id: r.input_id,
                output_id: r.output_id,
                volume: r.volume.clamp(0.0, 1.0),
                muted: r.muted,
                solo: r.solo,
                pan: r.pan.clamp(-1.0, 1.0),
            })
            .collect::<Vec<_>>();
        *self.routes.write() = mapped;

        let active_route_keys = self
            .routes
            .read()
            .iter()
            .map(|route| format!("{}=>{}", route.input_id, route.output_id))
            .collect::<HashSet<_>>();
        self.route_stats
            .write()
            .retain(|key, _| active_route_keys.contains(key));

        let output_ids = self
            .routes
            .read()
            .iter()
            .map(|r| r.output_id.clone())
            .collect::<HashSet<_>>();

        {
            let outputs = self.active_outputs.lock();
            for (output_id, handle) in outputs.iter() {
                if !output_ids.contains(output_id) {
                    handle.stop_signal.store(true, Ordering::SeqCst);
                }
            }
        }

        for output_id in output_ids {
            self.ensure_output_stream_for_id(&output_id);
        }
        Ok(())
    }

    pub fn set_runtime_config(&self, sample_rate: u32, buffer_size: u32) {
        let mut config = self.runtime_config.write();
        config.sample_rate = sample_rate.clamp(8_000, 192_000);
        config.buffer_size = buffer_size.clamp(32, 8_192);
    }

    pub fn add_audio_file(&self, path: String) -> Result<AudioSource> {
        let file_path = Path::new(&path);
        if !file_path.is_file() {
            return Err(anyhow::anyhow!("Audio file does not exist: {}", path));
        }

        let canonical_path = std::fs::canonicalize(file_path)
            .unwrap_or_else(|_| file_path.to_path_buf())
            .to_string_lossy()
            .into_owned();
        let (sample_rate, channels) = probe_audio_file(&canonical_path)?;
        let name = file_path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("Audio file")
            .to_string();
        let id = stable_device_id("file", &canonical_path);
        let source = FileSource {
            id: id.clone(),
            name: name.clone(),
            path: canonical_path,
            sample_rate,
            channels,
        };
        self.file_sources.write().insert(id.clone(), source);

        Ok(AudioSource {
            id,
            name,
            device_type: DeviceType::AudioFile,
            sample_rate,
            channels,
        })
    }

    pub async fn remove_audio_file(&self, device_id: &str) -> Result<()> {
        self.stop_capture(device_id.to_string()).await?;
        self.file_sources
            .write()
            .remove(device_id)
            .ok_or_else(|| anyhow::anyhow!("Audio file source not found: {}", device_id))?;
        Ok(())
    }

    pub async fn reconfigure(&self, sample_rate: u32, buffer_size: u32) -> Result<()> {
        self.set_runtime_config(sample_rate, buffer_size);

        let capture_ids = self
            .active_captures
            .lock()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for input_id in capture_ids {
            self.stop_capture(input_id).await?;
        }

        let routes = self.routes.read().clone();
        let input_ids = routes
            .iter()
            .map(|route| route.input_id.clone())
            .collect::<HashSet<_>>();
        let output_ids = routes
            .iter()
            .map(|route| route.output_id.clone())
            .collect::<HashSet<_>>();

        for handle in self.active_outputs.lock().values() {
            handle.stop_signal.store(true, Ordering::SeqCst);
        }
        thread::sleep(Duration::from_millis(150));

        for input_id in input_ids {
            self.start_capture(input_id).await?;
        }
        for output_id in output_ids {
            self.ensure_output_stream_for_id(&output_id);
        }
        Ok(())
    }

    pub async fn start_capture(&self, device_id: String) -> Result<()> {
        let stale_handle = {
            let mut captures = self.active_captures.lock();
            if let Some(handle) = captures.get(&device_id) {
                if !handle.thread_handle.is_finished() {
                    return Ok(());
                }
                captures.remove(&device_id)
            } else {
                None
            }
        };
        if let Some(handle) = stale_handle {
            let _ = handle.thread_handle.join();
        }

        if let Some(source) = self.file_sources.read().get(&device_id).cloned() {
            let sender = self.audio_sender.clone();
            let dsp_configs = self.dsp_configs.clone();
            let stop_signal = Arc::new(AtomicBool::new(false));
            let stop_for_thread = stop_signal.clone();
            let thread_handle = thread::spawn(move || {
                if let Err(error) =
                    Self::run_file_capture(source, sender, dsp_configs, stop_for_thread)
                {
                    eprintln!("audio file capture failed: {}", error);
                }
            });
            self.active_captures.lock().insert(
                device_id,
                CaptureHandle {
                    thread_handle,
                    stop_signal,
                },
            );
            return Ok(());
        }

        #[cfg(target_os = "windows")]
        if device_id == LOOPBACK_DEFAULT_ID {
            let sender = self.audio_sender.clone();
            let dev_id = device_id.clone();
            let dsp_configs = self.dsp_configs.clone();
            let stop_signal = Arc::new(AtomicBool::new(false));
            let stop_for_thread = stop_signal.clone();
            let thread_handle = thread::spawn(move || {
                if let Err(e) = Self::run_wasapi_loopback_capture(
                    sender,
                    dev_id,
                    dsp_configs,
                    stop_for_thread,
                    None,
                ) {
                    eprintln!("loopback capture failed: {}", e);
                }
            });

            self.active_captures.lock().insert(
                device_id,
                CaptureHandle {
                    thread_handle,
                    stop_signal,
                },
            );
            return Ok(());
        }

        #[cfg(target_os = "windows")]
        if device_id.starts_with("loopback_") || device_id.starts_with("loopback_out_") {
            let output_name = self.resolve_output_name_by_id(&device_id)?;
            let sender = self.audio_sender.clone();
            let dev_id = device_id.clone();
            let dsp_configs = self.dsp_configs.clone();
            let stop_signal = Arc::new(AtomicBool::new(false));
            let stop_for_thread = stop_signal.clone();
            let thread_handle = thread::spawn(move || {
                if let Err(e) = Self::run_wasapi_loopback_capture(
                    sender,
                    dev_id,
                    dsp_configs,
                    stop_for_thread,
                    Some(output_name),
                ) {
                    eprintln!("speaker loopback capture failed: {}", e);
                }
            });

            self.active_captures.lock().insert(
                device_id,
                CaptureHandle {
                    thread_handle,
                    stop_signal,
                },
            );
            return Ok(());
        }

        let device = self.resolve_input_device_by_id(&device_id)?;
        let runtime_config = *self.runtime_config.read();
        let (sample_format, config) = select_input_config(
            &device,
            runtime_config.sample_rate,
            runtime_config.buffer_size,
        )?;
        let sample_rate = config.sample_rate.0;
        let channels = config.channels as u16;
        let sender = self.audio_sender.clone();
        let dsp_configs = self.dsp_configs.clone();
        let stop_signal = Arc::new(AtomicBool::new(false));
        let stop_for_thread = stop_signal.clone();

        let dev_id = device_id.clone();
        let thread_handle = thread::spawn(move || {
            let run_result = match sample_format {
                SampleFormat::F32 => Self::run_capture_stream::<f32>(
                    &device,
                    &config,
                    sender,
                    dev_id,
                    dsp_configs,
                    stop_for_thread,
                    sample_rate,
                    channels,
                ),
                SampleFormat::I16 => Self::run_capture_stream::<i16>(
                    &device,
                    &config,
                    sender,
                    dev_id,
                    dsp_configs,
                    stop_for_thread,
                    sample_rate,
                    channels,
                ),
                SampleFormat::U16 => Self::run_capture_stream::<u16>(
                    &device,
                    &config,
                    sender,
                    dev_id,
                    dsp_configs,
                    stop_for_thread,
                    sample_rate,
                    channels,
                ),
                _ => Err(anyhow::anyhow!("Unsupported input sample format")),
            };

            if let Err(e) = run_result {
                eprintln!("capture stream failed: {}", e);
            }
        });

        self.active_captures.lock().insert(
            device_id,
            CaptureHandle {
                thread_handle,
                stop_signal,
            },
        );
        Ok(())
    }

    pub async fn stop_capture(&self, device_id: String) -> Result<()> {
        if let Some(handle) = self.active_captures.lock().remove(&device_id) {
            handle.stop_signal.store(true, Ordering::SeqCst);
            let _ = handle.thread_handle.join();
        }
        Ok(())
    }

    pub fn set_device_dsp(&self, device_id: &str, settings: DspSettings) -> Result<()> {
        self.dsp_configs
            .write()
            .insert(device_id.to_string(), settings);
        Ok(())
    }

    pub fn get_device_dsp(&self, device_id: &str) -> Result<DspSettings> {
        self.dsp_configs
            .read()
            .get(device_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("No DSP config for device {}", device_id))
    }

    pub fn get_all_dsp_settings(&self) -> Result<HashMap<String, DspSettings>> {
        Ok(self.dsp_configs.read().clone())
    }

    pub fn get_runtime_diagnostics(&self) -> RuntimeDiagnostics {
        let active_capture_sources = self
            .active_captures
            .lock()
            .keys()
            .cloned()
            .collect::<Vec<_>>();

        let active_output_streams = self
            .active_outputs
            .lock()
            .keys()
            .cloned()
            .collect::<Vec<_>>();

        let mut route_signal_activity = self
            .route_stats
            .read()
            .values()
            .cloned()
            .collect::<Vec<_>>();
        route_signal_activity.sort_by(|a, b| b.last_activity_ms.cmp(&a.last_activity_ms));

        RuntimeDiagnostics {
            active_capture_sources,
            active_output_streams,
            route_signal_activity,
        }
    }

    fn resolve_input_device_by_id(&self, device_id: &str) -> Result<Device> {
        if let Some(index_str) = device_id
            .strip_prefix("mic_")
            .filter(|suffix| suffix.chars().all(|c| c.is_ascii_digit()))
        {
            let index = index_str.parse::<usize>()?;
            if let Ok(mut iter) = self.host.input_devices() {
                return iter
                    .nth(index)
                    .ok_or_else(|| anyhow::anyhow!("Input device index {} not found", index));
            }
        }

        self.host
            .input_devices()?
            .find(|d| {
                d.name()
                    .map(|name| {
                        stable_device_id_for_name("mic", &name) == device_id
                            || name.contains(device_id)
                    })
                    .unwrap_or(false)
            })
            .ok_or_else(|| anyhow::anyhow!("Input device not found for id {}", device_id))
    }

    fn resolve_output_name_by_id(&self, device_id: &str) -> Result<String> {
        self.host
            .output_devices()?
            .enumerate()
            .find_map(|(index, device)| {
                let name = device.name().ok()?;
                let stable_loopback_id = stable_device_id_for_name("loopback", &name);
                let legacy_loopback_id = format!("loopback_out_{}", index);
                if stable_loopback_id == device_id || legacy_loopback_id == device_id {
                    Some(name)
                } else {
                    None
                }
            })
            .ok_or_else(|| anyhow::anyhow!("Output device not found for loopback id {}", device_id))
    }

    fn find_output_device_by_id(output_id: &str) -> Option<Device> {
        cpal::default_host()
            .output_devices()
            .ok()?
            .enumerate()
            .find_map(|(index, device)| {
                let name = device.name().ok()?;
                let stable_id = stable_device_id_for_name("out", &name);
                let legacy_id = format!("out_{}", index);
                if stable_id == output_id || legacy_id == output_id {
                    Some(device)
                } else {
                    None
                }
            })
    }

    fn ensure_output_stream_for_id(&self, output_id: &str) {
        if !output_id.starts_with("out_") {
            return;
        }

        let outputs_arc = self.active_outputs.clone();
        let routes_arc = self.routes.clone();
        let runtime_config = *self.runtime_config.read();
        let output_id_s = output_id.to_string();

        thread::spawn(move || {
            {
                let mut outputs = outputs_arc.lock();
                if let Some(existing) = outputs.get(&output_id_s) {
                    if !existing.stop_signal.load(Ordering::SeqCst) {
                        return;
                    }
                    outputs.remove(&output_id_s);
                }
            }

            let device = match Self::find_output_device_by_id(&output_id_s) {
                Some(device) => device,
                None => return,
            };

            let (sample_format, config) = match select_output_config(
                &device,
                runtime_config.sample_rate,
                runtime_config.buffer_size,
            ) {
                Ok(config) => config,
                Err(_) => return,
            };
            let sample_rate = config.sample_rate.0;
            let channels = config.channels as u16;

            let (tx, rx) = bounded::<(String, Vec<f32>)>(512);
            let stream_result = match sample_format {
                SampleFormat::F32 => Self::build_output_stream::<f32>(&device, &config, rx),
                SampleFormat::I16 => Self::build_output_stream::<i16>(&device, &config, rx),
                SampleFormat::U16 => Self::build_output_stream::<u16>(&device, &config, rx),
                _ => Err(anyhow::anyhow!("Unsupported output sample format")),
            };

            let stream = match stream_result {
                Ok(s) => s,
                Err(_) => return,
            };
            if stream.play().is_err() {
                return;
            }

            let stop_signal = Arc::new(AtomicBool::new(false));
            let stop_for_thread = stop_signal.clone();
            outputs_arc.lock().insert(
                output_id_s.clone(),
                OutputHandle {
                    sender: tx,
                    stop_signal: stop_signal.clone(),
                    sample_rate,
                    channels,
                },
            );

            let _stream = stream;
            while !stop_for_thread.load(Ordering::SeqCst)
                && routes_arc
                    .read()
                    .iter()
                    .any(|route| route.output_id == output_id_s)
            {
                thread::sleep(Duration::from_millis(100));
            }

            stop_for_thread.store(true, Ordering::SeqCst);
            let mut outputs = outputs_arc.lock();
            if let Some(current) = outputs.get(&output_id_s) {
                if Arc::ptr_eq(&current.stop_signal, &stop_signal) {
                    outputs.remove(&output_id_s);
                }
            }
        });
    }

    fn start_router_worker(&self, receiver: Receiver<AudioPacket>) {
        let routes = self.routes.clone();
        let outputs = self.active_outputs.clone();
        let route_stats = self.route_stats.clone();

        thread::spawn(move || {
            while let Ok(packet) = receiver.recv() {
                let current_routes = routes.read().clone();
                for route in current_routes
                    .iter()
                    .filter(|r| r.input_id == packet.input_id)
                {
                    if route.muted {
                        continue;
                    }

                    let output_has_solo = current_routes
                        .iter()
                        .any(|candidate| candidate.output_id == route.output_id && candidate.solo);
                    if output_has_solo && !route.solo {
                        continue;
                    }

                    let out_id = route.output_id.clone();
                    let output = outputs
                        .lock()
                        .get(&out_id)
                        .map(|handle| (handle.sender.clone(), handle.sample_rate, handle.channels));

                    let (sender, output_rate, output_channels) = match output {
                        Some(output) => output,
                        None => continue,
                    };

                    let mut converted = convert_audio(
                        &packet.samples,
                        packet.sample_rate,
                        packet.channels,
                        output_rate,
                        output_channels,
                    );
                    if (route.volume - 1.0).abs() >= f32::EPSILON {
                        for sample in &mut converted {
                            *sample *= route.volume;
                        }
                    }
                    apply_pan(&mut converted, output_channels, route.pan);

                    let (peak_db, rms_db, clipped_samples) = signal_stats(&converted);

                    let now_ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let key = format!("{}=>{}", route.input_id, route.output_id);
                    {
                        let mut stats = route_stats.write();
                        let entry = stats.entry(key.clone()).or_insert(RouteSignalStats {
                            key: key.clone(),
                            input_id: route.input_id.clone(),
                            output_id: route.output_id.clone(),
                            packets: 0,
                            samples: 0,
                            last_activity_ms: 0,
                            peak_db: -120.0,
                            rms_db: -120.0,
                            clipped_samples: 0,
                        });
                        entry.packets = entry.packets.saturating_add(1);
                        entry.samples = entry.samples.saturating_add(converted.len() as u64);
                        entry.last_activity_ms = now_ms;
                        entry.peak_db = peak_db;
                        entry.rms_db = rms_db;
                        entry.clipped_samples =
                            entry.clipped_samples.saturating_add(clipped_samples);
                    }

                    let _ = sender.try_send((key, converted));
                }
            }
        });
    }

    fn run_file_capture(
        source: FileSource,
        sender: Sender<AudioPacket>,
        dsp_configs: Arc<RwLock<HashMap<String, DspSettings>>>,
        stop_signal: Arc<AtomicBool>,
    ) -> Result<()> {
        while !stop_signal.load(Ordering::SeqCst) {
            let file = std::fs::File::open(&source.path)?;
            let mut hint = Hint::new();
            if let Some(extension) = Path::new(&source.path)
                .extension()
                .and_then(|value| value.to_str())
            {
                hint.with_extension(extension);
            }
            let media_source =
                MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
            let probed = get_probe().format(
                &hint,
                media_source,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )?;
            let mut format = probed.format;
            let track = format
                .default_track()
                .ok_or_else(|| anyhow::anyhow!("Audio file has no default track"))?;
            let track_id = track.id;
            let codec_params = track.codec_params.clone();
            let sample_rate = codec_params.sample_rate.unwrap_or(source.sample_rate);
            let channels = codec_params
                .channels
                .map(|value| value.count())
                .unwrap_or(usize::from(source.channels.max(1)));
            let mut decoder = get_codecs().make(&codec_params, &DecoderOptions::default())?;
            let mut active_settings = dsp_configs
                .read()
                .get(&source.id)
                .cloned()
                .unwrap_or_default();
            let mut pipeline = DspPipeline::from_settings_for_format(
                &active_settings,
                sample_rate,
                channels as u16,
            );
            let block_samples = channels.max(1) * 1_024;

            loop {
                if stop_signal.load(Ordering::SeqCst) {
                    return Ok(());
                }

                let packet = match format.next_packet() {
                    Ok(packet) => packet,
                    Err(SymphoniaError::IoError(_)) | Err(SymphoniaError::ResetRequired) => break,
                    Err(error) => return Err(error.into()),
                };
                if packet.track_id() != track_id {
                    continue;
                }

                let decoded = decoder.decode(&packet)?;
                let mut sample_buffer =
                    SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec());
                sample_buffer.copy_interleaved_ref(decoded);
                let samples = sample_buffer.samples();

                for chunk in samples.chunks(block_samples) {
                    if stop_signal.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    let next_settings = dsp_configs
                        .read()
                        .get(&source.id)
                        .cloned()
                        .unwrap_or_default();
                    if next_settings != active_settings {
                        pipeline = DspPipeline::from_settings_for_format(
                            &next_settings,
                            sample_rate,
                            channels as u16,
                        );
                        active_settings = next_settings;
                    }
                    let processed = pipeline.process(chunk);
                    let frames = (chunk.len() / channels.max(1)) as f64;
                    let _ = sender.try_send(AudioPacket {
                        input_id: source.id.clone(),
                        samples: processed,
                        sample_rate,
                        channels: channels as u16,
                    });
                    thread::sleep(Duration::from_secs_f64(
                        (frames / sample_rate.max(1) as f64).max(0.001),
                    ));
                }
            }

            thread::sleep(Duration::from_millis(25));
        }

        Ok(())
    }

    fn run_capture_stream<T>(
        device: &Device,
        config: &StreamConfig,
        sender: Sender<AudioPacket>,
        device_id: String,
        dsp_configs: Arc<RwLock<HashMap<String, DspSettings>>>,
        stop_signal: Arc<AtomicBool>,
        sample_rate: u32,
        channels: u16,
    ) -> Result<()>
    where
        T: Sample + SizedSample + Send + 'static,
        f32: cpal::FromSample<T>,
    {
        let err_fn = |err| eprintln!("capture stream error: {}", err);
        let mut active_settings = dsp_configs
            .read()
            .get(&device_id)
            .cloned()
            .unwrap_or_default();
        let mut pipeline =
            DspPipeline::from_settings_for_format(&active_settings, sample_rate, channels);
        let stream = device.build_input_stream(
            config,
            move |data: &[T], _| {
                let next_settings = dsp_configs
                    .read()
                    .get(&device_id)
                    .cloned()
                    .unwrap_or_default();
                if next_settings != active_settings {
                    pipeline = DspPipeline::from_settings_for_format(
                        &next_settings,
                        sample_rate,
                        channels,
                    );
                    active_settings = next_settings;
                }
                let samples: Vec<f32> = data.iter().map(|&s| f32::from_sample(s)).collect();
                let processed = pipeline.process(&samples);
                let _ = sender.try_send(AudioPacket {
                    input_id: device_id.clone(),
                    samples: processed,
                    sample_rate,
                    channels,
                });
            },
            err_fn,
            None,
        )?;
        stream.play()?;
        let _stream = stream;
        while !stop_signal.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn build_output_stream<T>(
        device: &Device,
        config: &StreamConfig,
        receiver: Receiver<(String, Vec<f32>)>,
    ) -> Result<cpal::Stream>
    where
        T: Sample + SizedSample + Send + 'static,
        T: cpal::FromSample<f32>,
    {
        let err_fn = |err| eprintln!("output stream error: {}", err);
        let mut pending: HashMap<String, VecDeque<f32>> = HashMap::new();

        let stream = device.build_output_stream(
            config,
            move |out: &mut [T], _| {
                while let Ok((source_id, samples)) = receiver.try_recv() {
                    let queue = pending.entry(source_id).or_default();
                    queue.extend(samples);
                    if queue.len() > 96_000 {
                        let excess = queue.len() - 96_000;
                        for _ in 0..excess {
                            queue.pop_front();
                        }
                    }
                }

                for output_sample in out.iter_mut() {
                    let mut mixed = 0.0f32;
                    for queue in pending.values_mut() {
                        if let Some(sample) = queue.pop_front() {
                            mixed += sample;
                        }
                    }
                    *output_sample = T::from_sample(soft_limit(mixed));
                }

                pending.retain(|_, queue| !queue.is_empty());
            },
            err_fn,
            None,
        )?;

        Ok(stream)
    }

    #[cfg(target_os = "windows")]
    fn run_wasapi_loopback_capture(
        sender: Sender<AudioPacket>,
        device_id: String,
        dsp_configs: Arc<RwLock<HashMap<String, DspSettings>>>,
        stop_signal: Arc<AtomicBool>,
        output_name: Option<String>,
    ) -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;

            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = if let Some(target_name) = output_name {
                let collection = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
                let count = collection.GetCount()?;
                let mut matching_device = None;
                for index in 0..count {
                    let candidate = collection.Item(index)?;
                    if wasapi_device_name(&candidate).as_deref() == Some(target_name.as_str()) {
                        matching_device = Some(candidate);
                        break;
                    }
                }
                matching_device.ok_or_else(|| {
                    anyhow::anyhow!("WASAPI output endpoint not found: {}", target_name)
                })?
            } else {
                enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?
            };

            let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

            let mix_format = audio_client.GetMixFormat()?;

            let stream_flags = AUDCLNT_STREAMFLAGS_LOOPBACK;
            let duration_100ns = 10_000_000i64 / 20; // 50ms
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                duration_100ns,
                0,
                mix_format,
                None,
            )?;

            let capture_client: IAudioCaptureClient = audio_client.GetService()?;
            audio_client.Start()?;

            let wf = *mix_format;
            let channels = wf.nChannels as usize;
            let sample_rate = wf.nSamplesPerSec;
            let bits_per_sample = wf.wBitsPerSample;
            let is_float = wf.wFormatTag == 3 || (wf.wFormatTag == 0xFFFE && bits_per_sample == 32);
            let mut active_settings = dsp_configs
                .read()
                .get(&device_id)
                .cloned()
                .unwrap_or_default();
            let mut pipeline = DspPipeline::from_settings_for_format(
                &active_settings,
                sample_rate,
                channels as u16,
            );

            while !stop_signal.load(Ordering::SeqCst) {
                let mut packet_size = capture_client.GetNextPacketSize()?;

                while packet_size > 0 {
                    let mut data_ptr = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;

                    capture_client.GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)?;

                    let total_samples = frames as usize * channels;
                    let mut samples = vec![0.0f32; total_samples];

                    if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) == 0 && !data_ptr.is_null() {
                        if is_float {
                            let in_slice =
                                std::slice::from_raw_parts(data_ptr as *const f32, total_samples);
                            samples.copy_from_slice(in_slice);
                        } else if bits_per_sample == 16 {
                            let in_slice =
                                std::slice::from_raw_parts(data_ptr as *const i16, total_samples);
                            for (i, s) in in_slice.iter().enumerate() {
                                samples[i] = *s as f32 / i16::MAX as f32;
                            }
                        }
                    }

                    capture_client.ReleaseBuffer(frames)?;

                    if !samples.is_empty() {
                        let next_settings = dsp_configs
                            .read()
                            .get(&device_id)
                            .cloned()
                            .unwrap_or_default();
                        if next_settings != active_settings {
                            pipeline = DspPipeline::from_settings_for_format(
                                &next_settings,
                                sample_rate,
                                channels as u16,
                            );
                            active_settings = next_settings;
                        }
                        let processed = pipeline.process(&samples);
                        let _ = sender.try_send(AudioPacket {
                            input_id: device_id.clone(),
                            samples: processed,
                            sample_rate,
                            channels: channels as u16,
                        });
                    }

                    packet_size = capture_client.GetNextPacketSize()?;
                }

                thread::sleep(Duration::from_millis(5));
            }

            audio_client.Stop()?;
            CoTaskMemFree(Some(mix_format as _));
            Ok(())
        }
    }
}
