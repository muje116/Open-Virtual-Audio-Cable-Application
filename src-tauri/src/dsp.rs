use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DspProcessor {
    pub gain: f32,
    pub muted: bool,
    pub noise_gate_threshold: f32,
    pub noise_gate_enabled: bool,
}

impl Default for DspProcessor {
    fn default() -> Self {
        DspProcessor {
            gain: 1.0,
            muted: false,
            noise_gate_threshold: 0.01,
            noise_gate_enabled: false,
        }
    }
}

impl DspProcessor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn process(&self, samples: &[f32]) -> Vec<f32> {
        if self.muted {
            return vec![0.0; samples.len()];
        }

        samples
            .iter()
            .map(|&sample| {
                let mut processed = sample * self.gain;
                if self.noise_gate_enabled {
                    processed = self.apply_noise_gate(processed);
                }
                processed.clamp(-1.0, 1.0)
            })
            .collect()
    }

    fn apply_noise_gate(&self, sample: f32) -> f32 {
        if sample.abs() < self.noise_gate_threshold {
            0.0
        } else {
            sample
        }
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 10.0);
    }

    pub fn set_mute(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn set_noise_gate(&mut self, enabled: bool, threshold: f32) {
        self.noise_gate_enabled = enabled;
        self.noise_gate_threshold = threshold.clamp(0.0, 1.0);
    }
}

#[derive(Debug, Clone)]
struct BiquadState {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: Vec<f32>,
    z2: Vec<f32>,
}

impl BiquadState {
    fn peaking(gain_db: f32, frequency: f32, sample_rate: f32, channels: usize) -> Self {
        let safe_sample_rate = sample_rate.max(1_000.0);
        let safe_frequency = frequency.min(safe_sample_rate * 0.45).max(1.0);
        let omega = 2.0 * std::f32::consts::PI * safe_frequency / safe_sample_rate;
        let alpha = omega.sin() / (2.0 * 1.0f32);
        let amplitude = 10.0f32.powf(gain_db / 40.0);
        let cos_omega = omega.cos();
        let a0 = 1.0 + alpha / amplitude;

        BiquadState {
            b0: (1.0 + alpha * amplitude) / a0,
            b1: (-2.0 * cos_omega) / a0,
            b2: (1.0 - alpha * amplitude) / a0,
            a1: (-2.0 * cos_omega) / a0,
            a2: (1.0 - alpha / amplitude) / a0,
            z1: vec![0.0; channels.max(1)],
            z2: vec![0.0; channels.max(1)],
        }
    }

    fn process(&mut self, sample: f32, channel: usize) -> f32 {
        let channel = channel.min(self.z1.len() - 1);
        let output = self.b0 * sample + self.z1[channel];
        self.z1[channel] = self.b1 * sample - self.a1 * output + self.z2[channel];
        self.z2[channel] = self.b2 * sample - self.a2 * output;
        output
    }
}

#[derive(Debug, Clone)]
pub struct Equalizer {
    pub bands: [f32; 5],
    sample_rate: f32,
    channels: usize,
    filters: Vec<BiquadState>,
}

impl Default for Equalizer {
    fn default() -> Self {
        Self::with_format([0.0; 5], 48_000, 2)
    }
}

impl Equalizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_format(bands: [f32; 5], sample_rate: u32, channels: u16) -> Self {
        let mut equalizer = Equalizer {
            bands,
            sample_rate: sample_rate.max(1) as f32,
            channels: usize::from(channels.max(1)),
            filters: Vec::new(),
        };
        equalizer.rebuild_filters();
        equalizer
    }

    fn rebuild_filters(&mut self) {
        let frequencies = [60.0, 250.0, 1_000.0, 4_000.0, 16_000.0];
        self.filters = frequencies
            .into_iter()
            .zip(self.bands)
            .map(|(frequency, gain)| {
                BiquadState::peaking(gain, frequency, self.sample_rate, self.channels)
            })
            .collect();
    }

    pub fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        if self.bands.iter().all(|gain| gain.abs() < 0.001) {
            return samples.to_vec();
        }

        samples
            .iter()
            .enumerate()
            .map(|(index, &sample)| {
                let channel = index % self.channels;
                let output = self
                    .filters
                    .iter_mut()
                    .fold(sample, |value, filter| filter.process(value, channel));
                output.clamp(-1.0, 1.0)
            })
            .collect()
    }

    pub fn set_band(&mut self, index: usize, gain: f32) {
        if index < 5 {
            self.bands[index] = gain.clamp(-12.0, 12.0);
            self.rebuild_filters();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Compressor {
    pub threshold: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
    pub enabled: bool,
    #[serde(skip)]
    envelope: f32,
    #[serde(skip)]
    sample_rate: f32,
}

impl Default for Compressor {
    fn default() -> Self {
        Self::with_sample_rate(48_000)
    }
}

impl Compressor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_sample_rate(sample_rate: u32) -> Self {
        Compressor {
            threshold: -20.0,
            ratio: 4.0,
            attack: 0.01,
            release: 0.1,
            enabled: false,
            envelope: 0.0,
            sample_rate: sample_rate.max(1) as f32,
        }
    }

    pub fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        if !self.enabled {
            self.envelope = 0.0;
            return samples.to_vec();
        }

        let threshold_linear = 10.0f32.powf(self.threshold / 20.0);
        let ratio = self.ratio.max(1.0);
        let attack_factor =
            1.0 - (-1.0 / (self.attack.max(0.001) * self.sample_rate.max(1.0))).exp();
        let release_factor =
            1.0 - (-1.0 / (self.release.max(0.01) * self.sample_rate.max(1.0))).exp();

        samples
            .iter()
            .map(|&sample| {
                let input_level = sample.abs();
                let factor = if input_level > self.envelope {
                    attack_factor
                } else {
                    release_factor
                };
                self.envelope += (input_level - self.envelope) * factor;

                let gain = if self.envelope > threshold_linear {
                    let excess_db = 20.0 * (self.envelope / threshold_linear).log10();
                    let reduction_db = excess_db * (1.0 - 1.0 / ratio);
                    10.0f32.powf(-reduction_db / 20.0)
                } else {
                    1.0
                };

                (sample * gain).clamp(-1.0, 1.0)
            })
            .collect()
    }

    pub fn set_threshold(&mut self, threshold: f32) {
        self.threshold = threshold.clamp(-60.0, 0.0);
    }

    pub fn set_ratio(&mut self, ratio: f32) {
        self.ratio = ratio.clamp(1.0, 20.0);
    }

    pub fn set_attack(&mut self, attack: f32) {
        self.attack = attack.clamp(0.001, 1.0);
    }

    pub fn set_release(&mut self, release: f32) {
        self.release = release.clamp(0.01, 2.0);
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DspSettings {
    pub gain: f32,
    pub noise_gate_enabled: bool,
    pub noise_gate_threshold: f32,
    pub eq_bands: [f32; 5],
    pub compressor_enabled: bool,
    pub compressor_threshold: f32,
    pub compressor_ratio: f32,
    pub compressor_attack: f32,
    pub compressor_release: f32,
}

impl Default for DspSettings {
    fn default() -> Self {
        DspSettings {
            gain: 1.0,
            noise_gate_enabled: false,
            noise_gate_threshold: -60.0,
            eq_bands: [0.0; 5],
            compressor_enabled: false,
            compressor_threshold: -20.0,
            compressor_ratio: 4.0,
            compressor_attack: 0.01,
            compressor_release: 0.1,
        }
    }
}

impl DspSettings {
    pub fn to_processor(&self) -> DspProcessor {
        DspProcessor {
            gain: self.gain,
            muted: false,
            noise_gate_threshold: 10.0f32.powf(self.noise_gate_threshold / 20.0),
            noise_gate_enabled: self.noise_gate_enabled,
        }
    }

    pub fn to_equalizer(&self) -> Equalizer {
        self.to_equalizer_for_format(48_000, 2)
    }

    pub fn to_equalizer_for_format(&self, sample_rate: u32, channels: u16) -> Equalizer {
        Equalizer::with_format(self.eq_bands, sample_rate, channels)
    }

    pub fn to_compressor(&self) -> Compressor {
        self.to_compressor_for_sample_rate(48_000)
    }

    pub fn to_compressor_for_sample_rate(&self, sample_rate: u32) -> Compressor {
        Compressor {
            threshold: self.compressor_threshold,
            ratio: self.compressor_ratio,
            attack: self.compressor_attack,
            release: self.compressor_release,
            enabled: self.compressor_enabled,
            envelope: 0.0,
            sample_rate: sample_rate.max(1) as f32,
        }
    }
}

#[derive(Clone)]
pub struct DspPipeline {
    pub processor: DspProcessor,
    pub equalizer: Equalizer,
    pub compressor: Compressor,
}

impl DspPipeline {
    pub fn from_settings(settings: &DspSettings) -> Self {
        Self::from_settings_for_format(settings, 48_000, 2)
    }

    pub fn from_settings_for_format(
        settings: &DspSettings,
        sample_rate: u32,
        channels: u16,
    ) -> Self {
        DspPipeline {
            processor: settings.to_processor(),
            equalizer: settings.to_equalizer_for_format(sample_rate, channels),
            compressor: settings.to_compressor_for_sample_rate(sample_rate),
        }
    }

    pub fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        let samples = self.processor.process(samples);
        let samples = self.equalizer.process(&samples);
        self.compressor.process(&samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dsp_processor_default_no_op() {
        let p = DspProcessor::default();
        let input = vec![0.5, -0.3, 0.0, 1.0, -1.0];
        let output = p.process(&input);
        assert_eq!(output.len(), input.len());
        assert!((output[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_dsp_processor_mute() {
        let mut p = DspProcessor::default();
        p.muted = true;
        let input = vec![0.5, -0.3];
        let output = p.process(&input);
        assert!(output.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn test_dsp_processor_gain() {
        let mut p = DspProcessor::default();
        p.gain = 2.0;
        let input = vec![0.5, -0.3];
        let output = p.process(&input);
        assert!((output[0] - 1.0).abs() < 1e-6);
        assert!((output[1] - (-0.6)).abs() < 1e-6);
    }

    #[test]
    fn test_dsp_processor_clamp() {
        let mut p = DspProcessor::default();
        p.gain = 10.0;
        let input = vec![1.0];
        let output = p.process(&input);
        assert!((output[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_noise_gate() {
        let mut p = DspProcessor::default();
        p.noise_gate_enabled = true;
        p.noise_gate_threshold = 0.1;
        let input = vec![0.05, 0.5, 0.01];
        let output = p.process(&input);
        assert!((output[0]).abs() < 1e-6);
        assert!((output[1] - 0.5).abs() < 1e-6);
        assert!((output[2]).abs() < 1e-6);
    }

    #[test]
    fn test_equalizer_default_no_op() {
        let mut eq = Equalizer::default();
        let input = vec![0.5, -0.3, 0.0];
        let output = eq.process(&input);
        assert_eq!(output.len(), input.len());
        assert_eq!(output, input);
    }

    #[test]
    fn test_equalizer_changes_signal_when_band_is_boosted() {
        let mut eq = Equalizer::with_format([6.0, 0.0, 0.0, 0.0, 0.0], 48_000, 1);
        let input = vec![0.25; 256];
        let output = eq.process(&input);
        assert!(output.iter().any(|sample| (*sample - 0.25).abs() > 0.001));
    }

    #[test]
    fn test_compressor_disabled() {
        let mut c = Compressor::default();
        let input = vec![0.5, -0.3];
        let output = c.process(&input);
        assert_eq!(output, input);
    }

    #[test]
    fn test_compressor_enabled() {
        let mut c = Compressor::with_sample_rate(48_000);
        c.enabled = true;
        c.threshold = -40.0;
        c.ratio = 10.0;
        c.attack = 0.01;
        c.release = 0.1;
        let input = vec![0.9; 48_000];
        let output = c.process(&input);
        assert_eq!(output.len(), input.len());
        assert!(output.last().copied().unwrap_or_default() < input[0]);
    }

    #[test]
    fn test_dsp_settings_to_pipeline() {
        let settings = DspSettings::default();
        let mut pipeline = DspPipeline::from_settings(&settings);
        let input = vec![0.5, -0.3];
        let output = pipeline.process(&input);
        assert_eq!(output.len(), 2);
    }

    #[test]
    fn test_dsp_pipeline_full_chain() {
        let settings = DspSettings {
            gain: 2.0,
            noise_gate_enabled: true,
            noise_gate_threshold: -40.0,
            eq_bands: [1.0, 0.0, 0.0, 0.0, 0.0],
            compressor_enabled: true,
            compressor_threshold: -30.0,
            compressor_ratio: 4.0,
            compressor_attack: 0.01,
            compressor_release: 0.1,
        };
        let mut pipeline = DspPipeline::from_settings(&settings);
        let input = vec![0.5, 0.0, -0.5];
        let output = pipeline.process(&input);
        assert_eq!(output.len(), 3);
        assert!(output[0] > 0.0);
        assert!((output[1]).abs() < 1e-6);
    }
}
