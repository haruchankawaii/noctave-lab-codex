//! Explicit microphone routing and opt-in, low-latency input processing.
//! Raw at 0 dB with stereo routing is bit-preserving for finite samples.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use uuid::Uuid;

use super::{BLOCK, CapturedFrame};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputMode {
    #[default]
    Raw,
    NoiseIsolated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputChannel {
    #[default]
    Stereo,
    Mono1,
    Mono2,
}
impl InputChannel {
    pub fn is_available(self, channels: u32) -> bool {
        match self {
            Self::Stereo | Self::Mono1 => channels >= 1,
            Self::Mono2 => channels >= 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputProcessingSettings {
    pub mode: InputMode,
    /// Manual gain applied to both the recording and software monitoring.
    pub gain_db: f32,
    /// Expander threshold after gain, in dBFS. Only used in Noise Isolated.
    pub noise_floor_db: f32,
    pub channel: InputChannel,
}
impl Default for InputProcessingSettings {
    fn default() -> Self {
        Self {
            mode: InputMode::Raw,
            gain_db: 0.0,
            noise_floor_db: -65.0,
            channel: InputChannel::Stereo,
        }
    }
}
impl InputProcessingSettings {
    pub fn sanitized(self) -> Self {
        Self {
            gain_db: if self.gain_db.is_finite() {
                self.gain_db.clamp(-12.0, 36.0)
            } else {
                0.0
            },
            noise_floor_db: if self.noise_floor_db.is_finite() {
                self.noise_floor_db.clamp(-90.0, -30.0)
            } else {
                -65.0
            },
            ..self
        }
    }
}

/// Settings shared with the capture callback without a mutex or allocation.
/// Only the UI/control thread writes. A callback keeps its last settings when a
/// write overlaps its snapshot; it never waits for the writer to run again.
pub(super) struct AtomicInputSettings {
    revision: AtomicU32,
    mode: AtomicU32,
    channel: AtomicU32,
    gain_db: AtomicU32,
    noise_floor_db: AtomicU32,
}
impl Default for AtomicInputSettings {
    fn default() -> Self {
        Self::new(InputProcessingSettings::default())
    }
}
impl AtomicInputSettings {
    pub(super) fn new(settings: InputProcessingSettings) -> Self {
        let settings = settings.sanitized();
        Self {
            revision: AtomicU32::new(0),
            mode: AtomicU32::new(settings.mode as u32),
            channel: AtomicU32::new(settings.channel as u32),
            gain_db: AtomicU32::new(settings.gain_db.to_bits()),
            noise_floor_db: AtomicU32::new(settings.noise_floor_db.to_bits()),
        }
    }
    pub(super) fn store(&self, settings: InputProcessingSettings) {
        let settings = settings.sanitized();
        self.revision.fetch_add(1, Ordering::SeqCst);
        self.mode.store(settings.mode as u32, Ordering::SeqCst);
        self.channel
            .store(settings.channel as u32, Ordering::SeqCst);
        self.gain_db
            .store(settings.gain_db.to_bits(), Ordering::SeqCst);
        self.noise_floor_db
            .store(settings.noise_floor_db.to_bits(), Ordering::SeqCst);
        self.revision.fetch_add(1, Ordering::SeqCst);
    }
    pub(super) fn snapshot(&self) -> Option<InputProcessingSettings> {
        let revision = self.revision.load(Ordering::SeqCst);
        if !revision.is_multiple_of(2) {
            return None;
        }
        let settings = InputProcessingSettings {
            mode: match self.mode.load(Ordering::SeqCst) {
                1 => InputMode::NoiseIsolated,
                _ => InputMode::Raw,
            },
            channel: match self.channel.load(Ordering::SeqCst) {
                1 => InputChannel::Mono1,
                2 => InputChannel::Mono2,
                _ => InputChannel::Stereo,
            },
            gain_db: f32::from_bits(self.gain_db.load(Ordering::SeqCst)),
            noise_floor_db: f32::from_bits(self.noise_floor_db.load(Ordering::SeqCst)),
        };
        (self.revision.load(Ordering::SeqCst) == revision).then_some(settings)
    }
}

pub(super) struct InputProcessor {
    settings: InputProcessingSettings,
    channels: u32,
    gain: f32,
    gain_target: f32,
    smoothing: f32,
    high_pass: f32,
    previous_input: [f32; 2],
    previous_output: [f32; 2],
    envelope: f32,
    envelope_release: f32,
    gate_gain: f32,
    gate_attack: f32,
    gate_release: f32,
}

/// A callback reads either the whole published routing matrix or retains its
/// previous one. UI writes never make the audio callback wait or allocate.
pub(super) struct AtomicMonitorMatrix {
    revision: AtomicU32,
    coefficients: [[AtomicU32; 2]; 2],
}
impl Default for AtomicMonitorMatrix {
    fn default() -> Self {
        Self {
            revision: AtomicU32::new(0),
            coefficients: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0))),
        }
    }
}
impl AtomicMonitorMatrix {
    pub(super) fn store(&self, matrix: [[f32; 2]; 2]) {
        self.revision.fetch_add(1, Ordering::SeqCst);
        for (atoms, row) in self.coefficients.iter().zip(matrix) {
            for (atom, coefficient) in atoms.iter().zip(row) {
                atom.store(coefficient.to_bits(), Ordering::SeqCst);
            }
        }
        self.revision.fetch_add(1, Ordering::SeqCst);
    }
    pub(super) fn snapshot(&self) -> Option<[[f32; 2]; 2]> {
        let revision = self.revision.load(Ordering::SeqCst);
        if !revision.is_multiple_of(2) {
            return None;
        }
        let matrix = self.coefficients.each_ref().map(|row| {
            row.each_ref()
                .map(|atom| f32::from_bits(atom.load(Ordering::SeqCst)))
        });
        (self.revision.load(Ordering::SeqCst) == revision).then_some(matrix)
    }
}
impl InputProcessor {
    pub(super) fn new(rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        Self {
            settings: InputProcessingSettings::default(),
            channels: 2,
            gain: 1.0,
            gain_target: 1.0,
            smoothing: (-1.0 / (rate * 0.005)).exp(),
            high_pass: (-std::f32::consts::TAU * 80.0 / rate).exp(),
            previous_input: [0.0; 2],
            previous_output: [0.0; 2],
            envelope: 0.0,
            envelope_release: (-1.0 / (rate * 0.080)).exp(),
            gate_gain: 1.0,
            gate_attack: (-1.0 / (rate * 0.003)).exp(),
            gate_release: (-1.0 / (rate * 0.180)).exp(),
        }
    }
    pub(super) fn set_channels(&mut self, channels: u32) {
        self.channels = channels;
    }
    pub(super) fn set_settings(&mut self, settings: InputProcessingSettings) -> bool {
        let settings = settings.sanitized();
        let routing_changed = settings.channel != self.settings.channel;
        if settings.mode != self.settings.mode || settings.channel != self.settings.channel {
            self.previous_input = [0.0; 2];
            self.previous_output = [0.0; 2];
            self.envelope = 0.0;
            self.gate_gain = 1.0;
        }
        self.gain_target = 10.0_f32.powf(settings.gain_db / 20.0);
        self.settings = settings;
        routing_changed
    }
    pub(super) fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            match self.settings.channel {
                InputChannel::Stereo if self.channels == 1 => frame[1] = frame[0],
                InputChannel::Stereo => {}
                InputChannel::Mono1 => frame[1] = frame[0],
                InputChannel::Mono2 if self.channels >= 2 => frame[0] = frame[1],
                InputChannel::Mono2 => *frame = [0.0; 2],
            }
            // Keep unity exactly unity; smooth only actual manual gain changes.
            if (self.gain - self.gain_target).abs() < 0.000_001 {
                self.gain = self.gain_target;
            } else {
                self.gain = self.gain_target + self.smoothing * (self.gain - self.gain_target);
            }
            for (channel, sample) in frame.iter_mut().enumerate() {
                if !sample.is_finite() {
                    *sample = 0.0;
                }
                if self.settings.mode == InputMode::NoiseIsolated {
                    let filtered = self.high_pass
                        * (self.previous_output[channel] + *sample - self.previous_input[channel]);
                    self.previous_input[channel] = *sample;
                    self.previous_output[channel] = filtered;
                    *sample = filtered;
                }
                // In Raw at unity, pass the sample through without floating-point
                // arithmetic. Quiet material, noise and even subnormal values
                // must not be altered by a previous isolation preset.
                if self.gain != 1.0 {
                    *sample *= self.gain;
                }
            }
            if self.settings.mode == InputMode::NoiseIsolated {
                let level = frame[0].abs().max(frame[1].abs());
                self.envelope = level.max(self.envelope * self.envelope_release);
                let level_db = 20.0 * self.envelope.max(1.0e-12).log10();
                // A gentle downward expander: no hard cut, no AGC or speech detection.
                let reduction_db =
                    ((self.settings.noise_floor_db - level_db).max(0.0) * 0.5).min(12.0);
                let target = 10.0_f32.powf(-reduction_db / 20.0);
                let smoothing = if target > self.gate_gain {
                    self.gate_attack
                } else {
                    self.gate_release
                };
                self.gate_gain = target + smoothing * (self.gate_gain - target);
                frame[0] *= self.gate_gain;
                frame[1] *= self.gate_gain;
            }
        }
    }
}

/// A separate, clock-continuous stream for monitoring. Capture and WAV writing
/// retain the original frames; only software monitoring interpolates clock drift.
pub(super) struct MonitorInput {
    frames: VecDeque<CapturedFrame>,
    phase: f64,
    step: f64,
    smoothed_fill: f64,
    target: usize,
    period: usize,
    started: bool,
    fade: f32,
    last: [f32; 2],
    pub(super) rebuffers: u64,
}
impl MonitorInput {
    pub(super) fn new(rate: u32) -> Self {
        let period = (rate as usize / 100).max(BLOCK);
        Self {
            frames: VecDeque::with_capacity(period * 4),
            phase: 0.0,
            step: 1.0,
            smoothed_fill: 0.0,
            target: period + period / 2 + BLOCK,
            period,
            started: false,
            fade: 0.0,
            last: [0.0; 2],
            rebuffers: 0,
        }
    }
    pub(super) fn configure(&mut self, input_period: usize, output_period: usize, rate: u32) {
        let observed = input_period.max(output_period);
        self.period = if observed > 0 {
            observed.max(BLOCK)
        } else {
            (rate as usize / 100).max(BLOCK)
        };
        self.target = self.period + self.period / 2 + BLOCK;
    }
    pub(super) fn push(&mut self, frame: CapturedFrame) {
        self.frames.push_back(frame);
    }
    pub(super) fn finish_capture(&mut self) {
        // Ordinary callback bursts are never trimmed. Recover only after a real
        // stall, bounding stale monitoring without removing samples from a take.
        if self.frames.len() > self.target + self.period * 4 {
            let keep = self.target + self.period / 2;
            self.frames.drain(..self.frames.len() - keep);
            self.reset();
            self.rebuffers += 1;
        }
    }
    fn reset(&mut self) {
        self.phase = 0.0;
        self.step = 1.0;
        self.started = false;
        self.fade = 0.0;
    }
    pub(super) fn reset_routing(&mut self) {
        self.frames.clear();
        self.reset();
        self.last = [0.0; 2];
    }
    pub(super) fn len(&self) -> usize {
        self.frames.len()
    }
    pub(super) fn capture_age(&self) -> Duration {
        self.frames
            .front()
            .map_or(Duration::ZERO, |frame| frame.at.elapsed())
    }
    pub(super) fn render(&mut self, output: &mut [[f32; 2]], rate: u32) {
        output.fill([0.0; 2]);
        if !self.started {
            // Startup must cover two callbacks plus block alignment. The worker
            // renders several blocks in a burst after each output callback;
            // starting on the first two input bursts can exhaust the queue when
            // the next callback is late. Steady playback keeps the lower target.
            if self.frames.len() < self.target + self.period / 2 {
                return;
            }
            self.started = true;
            self.smoothed_fill = self.frames.len() as f64;
        }
        // Occupancy is smoothed across asynchronous callback bursts. A tiny
        // fractional speed correction follows independent input/output clocks,
        // replacing periodic skipped samples or inserted zero-filled blocks.
        // Follow the device callback period, rather than using a fixed 250 ms
        // response. A small buffer has less headroom for clock drift; the fixed
        // response could exhaust it even though larger buffers stayed stable.
        let smoothing = (-(output.len() as f64) / (self.period as f64 * 25.0)).exp();
        let fill = self.frames.len() as f64 - output.len() as f64 * 0.5;
        self.smoothed_fill = fill + smoothing * (self.smoothed_fill - fill);
        let error = self.smoothed_fill - self.target as f64;
        let wanted = 1.0 + (error / (self.period as f64 * 100.0)).clamp(-0.003, 0.003);
        self.step += (wanted - self.step) * 0.02;
        let fade_step = 1.0 / (rate as f32 * 0.002).max(1.0);
        for index in 0..output.len() {
            let position = self.phase.floor() as usize;
            if position + 1 >= self.frames.len() {
                self.rebuffers += 1;
                self.frames.clear();
                let mut fade = self.fade;
                self.reset();
                // A true device interruption fades out instead of chopping the
                // last waveform discontinuously, then waits for a fresh preroll.
                for tail in &mut output[index..] {
                    fade = (fade - fade_step).max(0.0);
                    *tail = self.last.map(|sample| sample * fade);
                }
                return;
            }
            let left = self.frames[position].samples;
            let right = self.frames[position + 1].samples;
            let fraction = (self.phase - position as f64) as f32;
            self.last = std::array::from_fn(|channel| {
                left[channel] + (right[channel] - left[channel]) * fraction
            });
            self.fade = (self.fade + fade_step).min(1.0);
            output[index] = self.last.map(|sample| sample * self.fade);
            self.phase += self.step;
            let consumed = self.phase.floor() as usize;
            if consumed > 0 {
                self.frames.drain(..consumed.min(self.frames.len()));
                self.phase -= consumed as f64;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WaveformPeak {
    pub min: f32,
    pub max: f32,
}
#[derive(Clone, Debug)]
pub struct AudioRecordingPreview {
    pub track_id: Uuid,
    pub start_beat: f64,
    pub sample_rate: u32,
    /// Only frames accepted into the WAV writer, excluding the count-in.
    pub frames: u64,
    pub frames_per_peak: u64,
    /// Bounded envelope of the entire take, including its current partial bin.
    pub peaks: Vec<WaveformPeak>,
}
impl AudioRecordingPreview {
    pub(super) fn new(track_id: Uuid, start_beat: f64, sample_rate: u32) -> Self {
        Self {
            track_id,
            start_beat,
            sample_rate,
            frames: 0,
            frames_per_peak: (sample_rate / 100).max(1) as u64,
            peaks: Vec::with_capacity(2048),
        }
    }
    pub(super) fn append(&mut self, frames: &[[f32; 2]]) {
        for frame in frames {
            if self.frames.is_multiple_of(self.frames_per_peak) {
                if self.peaks.len() >= 2048 {
                    self.peaks = self
                        .peaks
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| WaveformPeak {
                            min: pair[0].min.min(pair[1].min),
                            max: pair[0].max.max(pair[1].max),
                        })
                        .collect();
                    self.frames_per_peak *= 2;
                }
                self.peaks.push(WaveformPeak::default());
            }
            if let Some(peak) = self.peaks.last_mut() {
                peak.min = peak.min.min(frame[0]).min(frame[1]);
                peak.max = peak.max.max(frame[0]).max(frame[1]);
            }
            self.frames += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(amplitude: f32, frequency: f32, count: usize) -> Vec<[f32; 2]> {
        (0..count)
            .map(|index| {
                let sample =
                    amplitude * (index as f32 * frequency * std::f32::consts::TAU / 48_000.0).sin();
                [sample, -sample]
            })
            .collect()
    }
    fn rms(frames: &[[f32; 2]]) -> f32 {
        (frames.iter().map(|frame| frame[0] * frame[0]).sum::<f32>() / frames.len() as f32).sqrt()
    }
    #[test]
    fn raw_stereo_unity_preserves_every_finite_sample_even_quiet_speech() {
        let mut processor = InputProcessor::new(48_000);
        let mut samples = vec![
            [0.0, -0.0],
            [f32::from_bits(1), -f32::from_bits(1)],
            [f32::MIN_POSITIVE, -f32::MIN_POSITIVE],
            [1.0e-7, -1.0e-7],
            [0.003, -0.004],
            [1.25, -1.5],
        ];
        let original = samples.clone();
        processor.process(&mut samples);
        for (actual, expected) in samples.iter().zip(original) {
            assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
        }
    }
    #[test]
    fn switching_isolation_to_raw_immediately_preserves_whispers_and_background_noise() {
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(InputProcessingSettings {
            mode: InputMode::NoiseIsolated,
            noise_floor_db: -30.0,
            ..Default::default()
        });
        let mut isolated_noise = vec![[1.0e-6, -2.0e-6]; 48_000];
        processor.process(&mut isolated_noise);
        assert!(isolated_noise.last().unwrap()[0].abs() < 1.0e-6);
        processor.set_settings(InputProcessingSettings::default());
        let mut raw = tone(1.0e-7, 137.0, 4_800);
        raw[123] = [f32::from_bits(1), -f32::from_bits(1)];
        let original = raw.clone();
        processor.process(&mut raw);
        for (actual, expected) in raw.into_iter().zip(original) {
            assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
        }
    }
    #[test]
    fn callback_keeps_quiet_raw_input_two_during_an_overlapping_settings_write() {
        let selected = InputProcessingSettings {
            channel: InputChannel::Mono2,
            ..Default::default()
        };
        let settings = AtomicInputSettings::new(selected);
        let mut processor = InputProcessor::new(48_000);
        processor.set_channels(2);
        processor.set_settings(settings.snapshot().unwrap());
        for block in 0..4 {
            // Model a preempted UI writer. The capture callback cannot spin or
            // mute input while waiting; its already selected input remains live.
            settings
                .revision
                .store(if block == 1 { 1 } else { 2 }, Ordering::SeqCst);
            if let Some(snapshot) = settings.snapshot() {
                processor.set_settings(snapshot);
            }
            let mut frames = [[0.5, 1.0e-7]; BLOCK];
            processor.process(&mut frames);
            assert!(
                frames
                    .iter()
                    .all(|frame| frame.map(f32::to_bits) == [1.0e-7_f32.to_bits(); 2])
            );
        }
    }
    #[test]
    fn monitor_matrix_snapshot_never_combines_two_track_routes() {
        let first = [[1.0, 0.0], [0.0, 1.0]];
        let second = [[0.0, 0.75], [0.25, 0.0]];
        let matrix = std::sync::Arc::new(AtomicMonitorMatrix::default());
        matrix.store(first);
        let writer_matrix = matrix.clone();
        let writer = std::thread::spawn(move || {
            for index in 0..10_000 {
                writer_matrix.store(if index % 2 == 0 { second } else { first });
            }
        });
        for _ in 0..20_000 {
            if let Some(snapshot) = matrix.snapshot() {
                assert!(snapshot == first || snapshot == second);
            }
        }
        writer.join().unwrap();
        assert_eq!(matrix.snapshot(), Some(first));
    }

    #[test]
    fn callback_settings_snapshot_never_combines_two_presets() {
        let first = InputProcessingSettings {
            mode: InputMode::Raw,
            channel: InputChannel::Mono1,
            gain_db: -12.0,
            noise_floor_db: -90.0,
        };
        let second = InputProcessingSettings {
            mode: InputMode::NoiseIsolated,
            channel: InputChannel::Mono2,
            gain_db: 36.0,
            noise_floor_db: -30.0,
        };
        let settings = std::sync::Arc::new(AtomicInputSettings::new(first));
        let writer_settings = std::sync::Arc::clone(&settings);
        let writer = std::thread::spawn(move || {
            for index in 0..10_000 {
                writer_settings.store(if index % 2 == 0 { second } else { first });
            }
        });
        for _ in 0..20_000 {
            if let Some(snapshot) = settings.snapshot() {
                assert!(snapshot == first || snapshot == second);
            }
        }
        writer.join().unwrap();
        assert_eq!(settings.snapshot(), Some(first));
    }
    #[test]
    fn mono_routing_duplicates_selected_xlr_input_without_averaging_it_down() {
        for (channel, expected) in [
            (InputChannel::Mono1, [0.25, 0.25]),
            (InputChannel::Mono2, [-0.5, -0.5]),
        ] {
            let mut processor = InputProcessor::new(48_000);
            processor.set_settings(InputProcessingSettings {
                channel,
                ..Default::default()
            });
            let mut frame = [[0.25, -0.5]];
            processor.process(&mut frame);
            assert_eq!(frame[0], expected);
        }
    }
    #[test]
    fn second_input_on_mono_driver_is_unavailable_and_never_copies_first_input() {
        let mut processor = InputProcessor::new(48_000);
        processor.set_channels(1);
        processor.set_settings(InputProcessingSettings {
            channel: InputChannel::Mono2,
            ..Default::default()
        });
        let mut frames = [[0.75, 0.0]; 128];
        processor.process(&mut frames);
        assert!(frames.iter().all(|frame| *frame == [0.0; 2]));
        assert!(!InputChannel::Mono2.is_available(1));
        assert!(InputChannel::Mono2.is_available(2));
        processor.set_settings(InputProcessingSettings {
            channel: InputChannel::Stereo,
            ..Default::default()
        });
        let mut mono = [[0.25, 0.0]];
        processor.process(&mut mono);
        assert_eq!(mono[0], [0.25; 2]);
    }
    fn continuous_monitor_simulation(drift: f64, blocks: usize) {
        let rate = 48_000;
        let period = 480;
        let mut monitor = MonitorInput::new(rate);
        monitor.configure(period, period, rate);
        let at = std::time::Instant::now();
        let mut captured_frames = 0;
        let mut previous = None::<f32>;
        let mut energy = 0.0_f64;
        let mut measured = 0;
        for block in 0..blocks {
            let elapsed = block * BLOCK;
            let available = ((elapsed as f64 * (1.0 + drift)) as usize / period + 1) * period;
            while captured_frames < available {
                let sample = (0.5
                    * (captured_frames as f64 * std::f64::consts::TAU * 440.0 / rate as f64).sin())
                    as f32;
                monitor.push(CapturedFrame {
                    source_key: 0,
                    samples: [sample, 0.25],
                    at,
                });
                captured_frames += 1;
            }
            monitor.finish_capture();
            let mut output = [[0.0; 2]; BLOCK];
            monitor.render(&mut output, rate);
            if elapsed > rate as usize {
                for frame in output {
                    assert!(
                        (frame[1] - 0.25).abs() < 1.0e-6,
                        "Monitoring inserted a gap at output frame {elapsed}"
                    );
                    if let Some(last) = previous {
                        assert!(
                            (frame[0] - last).abs() < 0.031,
                            "Monitoring skipped capture samples at output frame {elapsed}"
                        );
                    }
                    previous = Some(frame[0]);
                    energy += (frame[0] * frame[0]) as f64;
                    measured += 1;
                }
            }
        }
        assert_eq!(
            monitor.rebuffers, 0,
            "Regular asynchronous periods must not trigger recovery"
        );
        assert!(
            monitor.len() < period * 4,
            "Clock drift must not accumulate monitoring delay"
        );
        assert!(((energy / measured as f64).sqrt() - 0.35355).abs() < 0.002);
    }
    #[test]
    fn asynchronous_480_frame_callbacks_render_continuously_in_128_frame_blocks() {
        continuous_monitor_simulation(0.0, 6_000);
    }
    #[test]
    fn monitor_tracks_both_faster_and_slower_input_clocks_without_sample_drops() {
        for drift in [-0.001, 0.001] {
            continuous_monitor_simulation(drift, 20_000);
        }
    }
    #[test]
    fn monitor_handles_callback_jitter_and_render_bursts_without_gaps() {
        for drift in [-0.001, 0.0, 0.001] {
            for period in [128, 144, 240, 480] {
                for phase in [0, period / 4, period * 5 / 8] {
                    let mut monitor = MonitorInput::new(48_000);
                    monitor.configure(period, period, 48_000);
                    let timestamp = std::time::Instant::now();
                    let mut captured = 0;
                    let mut callback = 0;
                    let mut next_input = phase;
                    let mut next_output = period;
                    let mut output_queue = period;
                    let mut previous = None::<f32>;
                    let quarter = (period / 4) as i32;
                    let jitter = [0_i32, quarter, -quarter, quarter * 2, -quarter, 0];
                    loop {
                        let time = next_input.min(next_output);
                        // The old fixed controller exhausted 144/240-frame
                        // buffers after several seconds of clock drift.
                        if time >= 48_000 * 12 {
                            break;
                        }
                        if next_input <= next_output {
                            for _ in 0..period {
                                let sample = (0.5
                                    * (captured as f64 * std::f64::consts::TAU * 440.0 / 48_000.0)
                                        .sin()) as f32;
                                monitor.push(CapturedFrame {
                                    source_key: 0,
                                    // Keep an extremely quiet input audible as well
                                    // as the tone when clocks and callbacks drift.
                                    samples: [sample, 1.0e-7],
                                    at: timestamp,
                                });
                                captured += 1;
                            }
                            monitor.finish_capture();
                            callback += 1;
                            next_input =
                                ((callback * period) as f64 / (1.0 + drift)) as usize + phase;
                            next_input = next_input
                                .saturating_add_signed(jitter[callback % jitter.len()] as isize);
                        } else {
                            output_queue -= period;
                            while output_queue < period {
                                let mut output = [[0.0; 2]; BLOCK];
                                monitor.render(&mut output, 48_000);
                                output_queue += BLOCK;
                                if time > 48_000 {
                                    for frame in output {
                                        assert!(
                                            (frame[1] - 1.0e-7).abs() < 1e-12,
                                            "gap at time={time}, period={period}, drift={drift}, phase={phase}"
                                        );
                                        if let Some(last) = previous {
                                            assert!(
                                                (frame[0] - last).abs() < 0.031,
                                                "skip at time={time}, period={period}, drift={drift}, phase={phase}"
                                            );
                                        }
                                        previous = Some(frame[0]);
                                    }
                                }
                            }
                            next_output += period;
                        }
                    }
                    assert_eq!(
                        monitor.rebuffers, 0,
                        "jitter must not trigger monitor recovery at period={period}, drift={drift}, phase={phase}"
                    );
                }
            }
        }
    }
    #[test]
    fn manual_gain_increases_input_without_a_limiter_or_automatic_normalization() {
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(InputProcessingSettings {
            gain_db: 12.0,
            ..Default::default()
        });
        let mut samples = vec![[0.4, -0.4]; 48_000];
        processor.process(&mut samples);
        let last = samples.last().unwrap();
        assert!((last[0] - 0.4 * 10.0_f32.powf(12.0 / 20.0)).abs() < 0.0001);
        assert!(
            last[0] > 1.0,
            "The float take must preserve peaks above 0 dBFS"
        );
    }
    #[test]
    fn isolation_reduces_rumble_and_noise_but_preserves_low_level_voice() {
        let settings = InputProcessingSettings {
            mode: InputMode::NoiseIsolated,
            ..Default::default()
        };
        let mut voice = tone(0.001, 1_000.0, 48_000);
        let raw_voice = rms(&voice[24_000..]);
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(settings);
        processor.process(&mut voice);
        assert!(
            rms(&voice[24_000..]) > raw_voice * 0.95,
            "Quiet voice above the floor must not be chopped off"
        );
        let mut rumble = tone(0.1, 10.0, 48_000);
        let raw_rumble = rms(&rumble[24_000..]);
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(settings);
        processor.process(&mut rumble);
        assert!(rms(&rumble[24_000..]) < raw_rumble * 0.15);
        let mut noise = tone(1.0e-5, 1_000.0, 48_000);
        let raw_noise = rms(&noise[24_000..]);
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(settings);
        processor.process(&mut noise);
        let result = rms(&noise[24_000..]);
        assert!(result < raw_noise * 0.35);
        assert!(
            result > raw_noise * 0.24,
            "The expander must remain gentle rather than hard-muting quiet material"
        );
    }
    #[test]
    fn preview_is_bounded_and_preserves_transients_when_compacted() {
        let mut preview = AudioRecordingPreview::new(Uuid::new_v4(), 8.0, 1_000);
        let mut samples = vec![[0.0; 2]; 100_000];
        samples[123] = [-0.75, 0.2];
        samples[98_999] = [0.9, -0.5];
        preview.append(&samples);
        assert_eq!(preview.frames, 100_000);
        assert!(preview.peaks.len() <= 2048);
        assert_eq!(
            preview
                .peaks
                .iter()
                .map(|peak| peak.min)
                .fold(0.0, f32::min),
            -0.75
        );
        assert_eq!(
            preview
                .peaks
                .iter()
                .map(|peak| peak.max)
                .fold(0.0, f32::max),
            0.9
        );
        assert_eq!(
            preview.peaks.len() as u64,
            preview.frames.div_ceil(preview.frames_per_peak)
        );
    }
}
