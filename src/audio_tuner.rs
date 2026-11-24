//! Independent raw-input tuner tap. Capture performs only bounded SPSC writes;
//! pitch analysis and publication run outside recording/monitoring workers.
use crate::tuner::{TunerDetector, TunerReading, TunerSettings, TunerSource, TunerState};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CAPTURE_TIMEOUT: Duration = Duration::from_millis(250);
const MAX_BACKLOG: Duration = Duration::from_millis(100);
const READING_TIMEOUT: Duration = Duration::from_millis(400);
const ANALYSIS_BLOCK: usize = 256;

#[derive(Clone, Copy)]
struct Frame {
    sample: f32,
    epoch: u64,
    sequence: u64,
    at: Instant,
}

struct Published {
    settings: TunerSettings,
    epoch: u64,
    reading: TunerReading,
    at: Instant,
    drops: u64,
}

pub(super) struct Shared {
    // Single atomic publication keeps enable/source/epoch coherent in capture.
    // Calibration and the reading mutex are accessed only by UI/analysis.
    capture_config: AtomicU64,
    published: Mutex<Published>,
    available: [bool; 2],
    origin: Instant,
    capture_time_ns: AtomicU64,
    capture_failed: AtomicBool,
    drops: AtomicU64,
    running: AtomicBool,
}

fn empty_reading(state: TunerState) -> TunerReading {
    TunerReading {
        state,
        ..TunerReading::default()
    }
}

fn source_index(source: TunerSource) -> usize {
    match source {
        TunerSource::Input1 => 0,
        TunerSource::Input2 => 1,
    }
}

fn pack_config(settings: TunerSettings, epoch: u64) -> u64 {
    (epoch << 2) | ((source_index(settings.source) as u64) << 1) | u64::from(settings.enabled)
}

pub(super) struct TunerTap {
    producer: Producer<Frame>,
    shared: Arc<Shared>,
    config: u64,
    sequence: u64,
}

impl TunerTap {
    /// Once per callback, independent of transport, arming, monitor, and gain.
    pub(super) fn begin_callback(&mut self) {
        self.config = self.shared.capture_config.load(Ordering::Acquire);
        if self.config & 1 != 0 {
            let elapsed = self
                .shared
                .origin
                .elapsed()
                .as_nanos()
                .min(u64::MAX as u128) as u64;
            self.shared.mark_capture_at(elapsed);
        }
    }

    /// `physical` is the mapped physical pair before all input processing. This
    /// never alters the pair or either existing recording/monitor queue.
    pub(super) fn push_raw(&mut self, physical: [f32; 2], at: Instant) {
        if self.config & 1 == 0 {
            return;
        }
        let channel = ((self.config >> 1) & 1) as usize;
        if !self.shared.available[channel] {
            return;
        }
        self.sequence = self.sequence.wrapping_add(1);
        let sample = physical[channel];
        let frame = Frame {
            sample: if sample.is_finite() { sample } else { 0.0 },
            epoch: self.config >> 2,
            sequence: self.sequence,
            at,
        };
        if self.producer.push(frame).is_err() {
            // Drop only tuner data. A lost analysis interval invalidates the
            // old note immediately and forces a fresh window on the worker.
            self.shared.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn failure_flag(&self) -> Arc<Shared> {
        self.shared.clone()
    }
}

impl Shared {
    fn mark_capture_at(&self, elapsed: u64) {
        let previous = self.capture_time_ns.load(Ordering::Relaxed);
        if previous != 0 && Duration::from_nanos(elapsed.saturating_sub(previous)) > CAPTURE_TIMEOUT
        {
            // Clear an old note before capture becomes fresh: the worker may
            // not have run during the stall. Recovery requires a new window.
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
        self.capture_failed.store(false, Ordering::Relaxed);
        // A snapshot observing this timestamp also observes the discontinuity.
        self.capture_time_ns
            .store(elapsed.max(1), Ordering::Release);
    }

    pub(super) fn mark_input_failed(&self) {
        self.capture_failed.store(true, Ordering::Relaxed);
        // Resumed capture must rebuild the window, even if a driver recovers
        // before the stale-input timeout. Reuse the discontinuity generation.
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) struct TunerRuntime {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl TunerRuntime {
    pub(super) fn new(rate: u32, available: [bool; 2]) -> Result<(Self, TunerTap), String> {
        let capacity = (rate as usize / 8).max(ANALYSIS_BLOCK * 2);
        let (shared, tap, consumer) = make_tap(available, capacity);
        let worker_shared = shared.clone();
        let worker = thread::Builder::new()
            .name("guitar-tuner".into())
            .spawn(move || analyze(worker_shared, consumer, rate))
            .map_err(|error| format!("Tuner worker could not start: {error}"))?;
        Ok((
            Self {
                shared,
                worker: Some(worker),
            },
            tap,
        ))
    }

    pub(super) fn configure(&self, settings: TunerSettings) {
        // Presets are targets for the UI. A string selection cannot change capture.
        let settings = TunerSettings {
            preset: Default::default(),
            ..settings.sanitized()
        };
        let mut published = self.shared.published.lock().unwrap();
        if settings == published.settings {
            return;
        }
        published.settings = settings;
        published.epoch = published.epoch.wrapping_add(1).max(1);
        published.reading =
            empty_reading(if self.shared.available[source_index(settings.source)] {
                TunerState::Listening
            } else {
                TunerState::NoInput
            });
        published.at = Instant::now();
        published.drops = self.shared.drops.load(Ordering::Relaxed);
        self.shared
            .capture_config
            .store(pack_config(settings, published.epoch), Ordering::Release);
    }

    pub(super) fn reading(&self) -> Option<TunerReading> {
        snapshot(&self.shared, Instant::now())
    }

    pub(super) fn shutdown(&mut self) {
        self.shared.running.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            // Native bounded analysis owns no device or third-party DLL.
            worker.thread().unpark();
            let deadline = Instant::now() + Duration::from_millis(250);
            while !worker.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            if worker.is_finished() {
                let _ = worker.join();
            } else {
                // Under scheduler starvation, the worker retains its buffers
                // and exits when scheduled; device/UI teardown can continue.
                drop(worker);
            }
        }
    }
}

impl Drop for TunerRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn make_tap(available: [bool; 2], capacity: usize) -> (Arc<Shared>, TunerTap, Consumer<Frame>) {
    let origin = Instant::now();
    let settings = TunerSettings::default();
    let shared = Arc::new(Shared {
        capture_config: AtomicU64::new(pack_config(settings, 1)),
        published: Mutex::new(Published {
            settings,
            epoch: 1,
            reading: TunerReading::default(),
            at: origin,
            drops: 0,
        }),
        available,
        origin,
        capture_time_ns: AtomicU64::new(0),
        capture_failed: AtomicBool::new(false),
        drops: AtomicU64::new(0),
        running: AtomicBool::new(true),
    });
    let (producer, consumer) = RingBuffer::new(capacity);
    let tap = TunerTap {
        producer,
        shared: shared.clone(),
        config: 0,
        sequence: 0,
    };
    (shared, tap, consumer)
}

fn snapshot(shared: &Shared, now: Instant) -> Option<TunerReading> {
    let published = shared.published.lock().unwrap();
    if !published.settings.enabled {
        return None;
    }
    let captured = shared.capture_time_ns.load(Ordering::Acquire);
    let elapsed = now.saturating_duration_since(shared.origin);
    if !shared.available[source_index(published.settings.source)]
        || shared.capture_failed.load(Ordering::Relaxed)
        || captured == 0
        || elapsed.saturating_sub(Duration::from_nanos(captured)) > CAPTURE_TIMEOUT
    {
        return Some(empty_reading(TunerState::NoInput));
    }
    if shared.drops.load(Ordering::Relaxed) != published.drops
        || now.saturating_duration_since(published.at) > READING_TIMEOUT
    {
        return Some(empty_reading(TunerState::Listening));
    }
    Some(published.reading)
}

fn publish(shared: &Shared, epoch: u64, drops: u64, reading: TunerReading) {
    let mut published = shared.published.lock().unwrap();
    // A config change or overflow during analysis must never overtake a newer
    // empty snapshot or repaint a note from the previous source/calibration.
    if published.epoch == epoch && shared.drops.load(Ordering::Relaxed) == drops {
        published.reading = reading;
        published.at = Instant::now();
        published.drops = drops;
    }
}

fn analyze(shared: Arc<Shared>, mut consumer: Consumer<Frame>, rate: u32) {
    lower_worker_priority();
    let mut detector = TunerDetector::new(rate);
    let mut epoch = 0;
    let mut drops = 0;
    let mut sequence = None;
    let mut previous_time: Option<Instant> = None;
    let mut block = [0.0_f32; ANALYSIS_BLOCK];
    let mut count = 0;
    let mut stale = false;
    while shared.running.load(Ordering::Acquire) {
        let (settings, current_epoch) = {
            let published = shared.published.lock().unwrap();
            (published.settings, published.epoch)
        };
        let current_drops = shared.drops.load(Ordering::Relaxed);
        if current_epoch != epoch || current_drops != drops {
            epoch = current_epoch;
            drops = current_drops;
            detector.configure(settings);
            detector.reset();
            sequence = None;
            previous_time = None;
            count = 0;
            // Old packets cannot initialize a new source or calibration. An
            // overflow interval has a hole, so start from the next callback.
            let queued = consumer.slots();
            for _ in 0..queued {
                let _ = consumer.pop();
            }
            publish(&shared, epoch, drops, empty_reading(TunerState::Listening));
        }
        if !settings.enabled || !shared.available[source_index(settings.source)] {
            thread::park_timeout(Duration::from_millis(5));
            continue;
        }
        let mut received = false;
        // One pass is bounded by the ring capacity even under continuous input.
        let available = consumer.slots();
        for _ in 0..available {
            if !shared.running.load(Ordering::Relaxed) {
                break;
            }
            let Ok(frame) = consumer.pop() else {
                break;
            };
            if frame.epoch != epoch || frame.at.elapsed() > MAX_BACKLOG {
                detector.reset();
                count = 0;
                sequence = None;
                previous_time = None;
                publish(&shared, epoch, drops, empty_reading(TunerState::Listening));
                continue;
            }
            if sequence.is_some_and(|previous: u64| previous.wrapping_add(1) != frame.sequence)
                || previous_time.is_some_and(|at| capture_gap(at, frame.at))
            {
                detector.reset();
                count = 0;
                publish(&shared, epoch, drops, empty_reading(TunerState::Listening));
            }
            sequence = Some(frame.sequence);
            previous_time = Some(frame.at);
            received = true;
            stale = false;
            block[count] = frame.sample;
            count += 1;
            if count == ANALYSIS_BLOCK {
                let reading = if block.iter().all(|sample| sample.abs() <= 1.0e-8) {
                    detector.reset();
                    empty_reading(TunerState::Silence)
                } else {
                    detector.process(&block)
                };
                publish(&shared, epoch, drops, reading);
                count = 0;
            }
        }
        let captured = shared.capture_time_ns.load(Ordering::Relaxed);
        let capture_age = shared
            .origin
            .elapsed()
            .saturating_sub(Duration::from_nanos(captured));
        if !stale && (captured == 0 || capture_age > CAPTURE_TIMEOUT) {
            detector.reset();
            count = 0;
            sequence = None;
            previous_time = None;
            stale = true;
            publish(&shared, epoch, drops, empty_reading(TunerState::NoInput));
        }
        if !received {
            thread::park_timeout(Duration::from_millis(5));
        }
    }
}

fn capture_gap(previous: Instant, current: Instant) -> bool {
    // Normal packet boundaries preserve adjacent sample times. A large clock
    // jump must not join pre-stall and resumed samples into one pitch window.
    current.saturating_duration_since(previous) > Duration::from_millis(50)
        || previous.saturating_duration_since(current) > Duration::from_millis(50)
}

#[cfg(windows)]
fn lower_worker_priority() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
    }
    // SAFETY: the current-thread pseudo handle is valid on this worker. Below
    // normal priority is nonfatal and does not change any audio callback.
    unsafe {
        SetThreadPriority(GetCurrentThread(), -1);
    }
}

#[cfg(not(windows))]
fn lower_worker_priority() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::input_processing::{InputMode, InputProcessingSettings, InputProcessor};

    fn enabled(source: TunerSource) -> TunerSettings {
        TunerSettings {
            enabled: true,
            source,
            ..TunerSettings::default()
        }
    }

    fn test_runtime(
        available: [bool; 2],
        capacity: usize,
    ) -> (TunerRuntime, TunerTap, Consumer<Frame>) {
        let (shared, tap, consumer) = make_tap(available, capacity);
        (
            TunerRuntime {
                shared,
                worker: None,
            },
            tap,
            consumer,
        )
    }

    fn tracked() -> TunerReading {
        TunerReading {
            state: TunerState::Tracking,
            frequency_hz: 110.0,
            midi_note: 45,
            confidence: 0.99,
            level_dbfs: -16.0,
            ..TunerReading::default()
        }
    }

    fn set_tracked(runtime: &TunerRuntime) -> u64 {
        let epoch = runtime.shared.published.lock().unwrap().epoch;
        publish(&runtime.shared, epoch, 0, tracked());
        epoch
    }

    #[test]
    fn raw_tap_ignores_processing_gain_gate_and_record_monitor_activity() {
        let (runtime, mut tap, mut consumer) = test_runtime([true; 2], 32);
        runtime.configure(enabled(TunerSource::Input2));
        tap.begin_callback();
        let physical = [0.125, -0.03125];
        tap.push_raw(physical, Instant::now());
        let mut processed = [physical];
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(InputProcessingSettings {
            mode: InputMode::NoiseIsolated,
            gain_db: 24.0,
            ..InputProcessingSettings::default()
        });
        processor.process(&mut processed);
        assert_eq!(
            consumer.pop().unwrap().sample.to_bits(),
            physical[1].to_bits()
        );
        assert_ne!(processed[0], physical);
        assert_eq!(physical, [0.125, -0.03125]);
    }

    #[test]
    fn unavailable_input_two_never_falls_back_to_input_one() {
        let (runtime, mut tap, mut consumer) = test_runtime([true, false], 8);
        runtime.configure(enabled(TunerSource::Input2));
        tap.begin_callback();
        tap.push_raw([0.8, 0.0], Instant::now());
        assert!(consumer.pop().is_err());
        let reading = runtime.reading().unwrap();
        assert_eq!(reading.state, TunerState::NoInput);
        assert_eq!(reading.frequency_hz, 0.0);
        runtime.configure(enabled(TunerSource::Input1));
        tap.begin_callback();
        tap.push_raw([0.8, 0.0], Instant::now());
        assert_eq!(consumer.pop().unwrap().sample, 0.8);
    }

    #[test]
    fn disable_source_and_calibration_clear_readings_and_reject_old_publications() {
        let (runtime, mut tap, _consumer) = test_runtime([true; 2], 8);
        runtime.configure(enabled(TunerSource::Input1));
        tap.begin_callback();
        let old_epoch = set_tracked(&runtime);
        assert_eq!(runtime.reading().unwrap().state, TunerState::Tracking);
        runtime.configure(enabled(TunerSource::Input2));
        publish(&runtime.shared, old_epoch, 0, tracked());
        assert_eq!(runtime.reading().unwrap().state, TunerState::Listening);
        assert_eq!(runtime.reading().unwrap().frequency_hz, 0.0);
        let source_epoch = set_tracked(&runtime);
        runtime.configure(TunerSettings {
            reference_hz: 442.0,
            ..enabled(TunerSource::Input2)
        });
        publish(&runtime.shared, source_epoch, 0, tracked());
        assert_eq!(runtime.reading().unwrap().state, TunerState::Listening);
        runtime.configure(TunerSettings::default());
        assert!(runtime.reading().is_none());
        tap.begin_callback();
        tap.push_raw([0.5; 2], Instant::now());
        assert!(runtime.reading().is_none());
    }

    #[test]
    fn unchanged_settings_keep_current_reading() {
        let (runtime, mut tap, _) = test_runtime([true; 2], 8);
        let settings = enabled(TunerSource::Input1);
        runtime.configure(settings);
        tap.begin_callback();
        let epoch = set_tracked(&runtime);
        runtime.configure(settings);
        assert_eq!(runtime.shared.published.lock().unwrap().epoch, epoch);
        assert_eq!(runtime.reading().unwrap().state, TunerState::Tracking);
    }

    #[test]
    fn stale_failed_or_unanalyzed_capture_cannot_leave_a_frozen_note() {
        let (runtime, mut tap, _) = test_runtime([true; 2], 8);
        runtime.configure(enabled(TunerSource::Input1));
        tap.begin_callback();
        set_tracked(&runtime);
        let future = Instant::now() + CAPTURE_TIMEOUT + Duration::from_millis(1);
        let stale = snapshot(&runtime.shared, future).unwrap();
        assert_eq!(stale.state, TunerState::NoInput);
        assert_eq!(stale.frequency_hz, 0.0);
        runtime.shared.mark_input_failed();
        assert_eq!(runtime.reading().unwrap().state, TunerState::NoInput);
        tap.begin_callback();
        assert_eq!(runtime.reading().unwrap().state, TunerState::Listening);
        assert_eq!(runtime.reading().unwrap().frequency_hz, 0.0);
        // Publication begun before the error cannot repaint the old note.
        let epoch = runtime.shared.published.lock().unwrap().epoch;
        publish(&runtime.shared, epoch, 0, tracked());
        assert_eq!(runtime.reading().unwrap().frequency_hz, 0.0);
        runtime.shared.published.lock().unwrap().at =
            Instant::now() - READING_TIMEOUT - Duration::from_millis(1);
        assert_eq!(runtime.reading().unwrap().state, TunerState::Listening);
    }

    #[test]
    fn resumed_capture_invalidates_stale_note_before_worker_runs() {
        let (runtime, _tap, _) = test_runtime([true; 2], 8);
        runtime.configure(enabled(TunerSource::Input1));
        runtime.shared.mark_capture_at(1);
        let epoch = set_tracked(&runtime);
        assert_eq!(runtime.reading().unwrap().state, TunerState::Tracking);
        runtime
            .shared
            .mark_capture_at(CAPTURE_TIMEOUT.as_nanos() as u64 + 2);
        assert_eq!(runtime.reading().unwrap().state, TunerState::Listening);
        assert_eq!(runtime.reading().unwrap().frequency_hz, 0.0);
        publish(&runtime.shared, epoch, 0, tracked());
        assert_eq!(runtime.reading().unwrap().frequency_hz, 0.0);
    }

    #[test]
    fn discontinuous_capture_timestamps_require_a_fresh_window() {
        let at = Instant::now();
        assert!(!capture_gap(
            at,
            at + Duration::from_secs_f64(1.0 / 48_000.0)
        ));
        assert!(!capture_gap(at, at + Duration::from_millis(4)));
        assert!(capture_gap(at, at + Duration::from_millis(80)));
        assert!(capture_gap(at + Duration::from_millis(80), at));
    }

    #[test]
    fn full_tuner_ring_only_drops_tuner_data_and_invalidates_old_notes() {
        let (runtime, mut tap, mut consumer) = test_runtime([true; 2], 2);
        runtime.configure(enabled(TunerSource::Input1));
        tap.begin_callback();
        let epoch = set_tracked(&runtime);
        for sample in [0.1, 0.2, 0.3, 0.4] {
            tap.push_raw([sample, 0.0], Instant::now());
        }
        assert_eq!(runtime.shared.drops.load(Ordering::Relaxed), 2);
        assert_eq!(runtime.reading().unwrap().state, TunerState::Listening);
        publish(&runtime.shared, epoch, 0, tracked());
        assert_eq!(runtime.reading().unwrap().frequency_hz, 0.0);
        assert_eq!(consumer.pop().unwrap().sample, 0.1);
        assert_eq!(consumer.pop().unwrap().sample, 0.2);
        assert!(consumer.pop().is_err());
    }

    #[test]
    fn callback_configuration_is_coherent_and_ring_frames_have_epoch_and_gap_sequence() {
        let (runtime, mut tap, mut consumer) = test_runtime([true; 2], 1);
        runtime.configure(enabled(TunerSource::Input1));
        tap.begin_callback();
        tap.push_raw([0.1, 0.9], Instant::now());
        tap.push_raw([0.2, 0.8], Instant::now());
        let before = consumer.pop().unwrap();
        runtime.configure(enabled(TunerSource::Input2));
        tap.begin_callback();
        tap.push_raw([0.3, 0.7], Instant::now());
        let after = consumer.pop().unwrap();
        assert_eq!(before.sample, 0.1);
        assert_eq!(after.sample, 0.7);
        assert!(after.epoch > before.epoch);
        assert_eq!(after.sequence, before.sequence + 2);
    }

    #[test]
    fn native_worker_shuts_down_and_joins_without_capture_or_devices() {
        let (mut runtime, _tap) = TunerRuntime::new(48_000, [true; 2]).unwrap();
        runtime.configure(enabled(TunerSource::Input1));
        let started = Instant::now();
        runtime.shutdown();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(runtime.worker.is_none());
    }

    #[test]
    fn exact_zero_packets_clear_detector_and_no_input_is_explicit() {
        let (mut runtime, mut tap) = TunerRuntime::new(48_000, [true; 2]).unwrap();
        runtime.configure(enabled(TunerSource::Input1));
        // Keep feeding the live worker until it publishes silence; a fixed
        // number of sleeps can finish before a low-priority worker is scheduled.
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            tap.begin_callback();
            for _ in 0..ANALYSIS_BLOCK {
                tap.push_raw([0.0; 2], Instant::now());
            }
            thread::sleep(Duration::from_millis(8));
            if runtime.reading().unwrap().state == TunerState::Silence {
                break;
            }
        }
        assert_eq!(runtime.reading().unwrap().state, TunerState::Silence);
        runtime.shutdown();
        let (no_input, mut unused) = TunerRuntime::new(48_000, [false; 2]).unwrap();
        no_input.configure(enabled(TunerSource::Input1));
        unused.begin_callback();
        assert_eq!(no_input.reading().unwrap().state, TunerState::NoInput);
    }
}
