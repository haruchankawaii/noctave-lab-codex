//! Clock-corrected dry WASAPI monitoring, owned by the output callback.
//! Its capture ring and storage never depend on disk, plug-in or render workers.
use super::{BLOCK, CapturedFrame};
use std::collections::VecDeque;
use std::time::Duration;

pub(super) struct CallbackMonitor {
    frames: VecDeque<CapturedFrame>,
    capacity: usize,
    source_key: u32,
    rate: u32,
    period: usize,
    target: usize,
    phase: f64,
    step: f64,
    smoothed_fill: f64,
    started: bool,
    fade: f32,
    last: [f32; 2],
    fade_out_remaining: usize,
    pub(super) rebuffers: u64,
}

impl CallbackMonitor {
    pub(super) fn new(rate: u32, capacity: usize) -> Self {
        let rate = rate.max(1);
        let period = (rate as usize / 100).max(BLOCK);
        let capacity = capacity.max(period * 4).max(BLOCK * 8);
        Self {
            frames: VecDeque::with_capacity(capacity),
            capacity,
            source_key: 0,
            rate,
            period,
            target: period + period / 2 + BLOCK,
            phase: 0.0,
            step: 1.0,
            smoothed_fill: 0.0,
            started: false,
            fade: 0.0,
            last: [0.0; 2],
            fade_out_remaining: 0,
            rebuffers: 0,
        }
    }

    /// Supply negotiated engine periods, never the varying size of free space
    /// returned by a render callback. A late 960-frame packet does not mean a
    /// 480-frame device has changed its clock or required monitoring latency.
    pub(super) fn configure(&mut self, input_period: usize, output_period: usize) {
        let observed = input_period.max(output_period);
        if observed == 0 {
            return;
        }
        let observed = observed.max(BLOCK);
        if observed != self.period {
            self.period = observed;
            self.target = (observed + observed / 2 + BLOCK)
                .min(self.capacity.saturating_sub(observed / 2 + 2));
        }
    }

    /// Drain at most the capture frames available on entry. The input callback
    /// can keep producing without extending this output callback's deadline.
    pub(super) fn prepare(
        &mut self,
        input: &mut rtrb::Consumer<CapturedFrame>,
        output_frames: usize,
        input_period: usize,
        output_period: usize,
    ) {
        self.configure(input_period, output_period);
        let available = input.slots();
        let mut overflow = false;
        for _ in 0..available {
            let Ok(frame) = input.pop() else { break };
            if frame.source_key != self.source_key {
                continue;
            }
            if self.frames.len() == self.capacity {
                self.frames.pop_front();
                overflow = true;
            }
            self.frames.push_back(frame);
        }
        if overflow || self.frames.len() > self.target + self.period * 4 {
            // Discard only stale monitor frames after a real interruption.
            // The independent WAV capture ring retains every input sample.
            let keep = (self.target + self.period / 2).min(self.capacity);
            let discard = self.frames.len().saturating_sub(keep);
            for _ in 0..discard {
                self.frames.pop_front();
            }
            self.reset_clock();
            self.rebuffers += 1;
        }
        if !self.started {
            let preroll = self.target + self.period / 2;
            if self.frames.len() < preroll {
                return;
            }
            self.started = true;
            self.smoothed_fill = self.frames.len() as f64;
        }
        let fill = self.frames.len() as f64 - output_frames as f64 * 0.5;
        let smoothing = (-(output_frames as f64) / (self.period as f64 * 25.0)).exp();
        self.smoothed_fill = fill + smoothing * (self.smoothed_fill - fill);
        let wanted = 1.0
            + ((self.smoothed_fill - self.target as f64) / (self.period as f64 * 100.0))
                .clamp(-0.003, 0.003);
        let step_smoothing = (-(output_frames as f64) / (self.period as f64 * 14.0)).exp();
        self.step = wanted + step_smoothing * (self.step - wanted);
    }

    pub(super) fn next_frame(&mut self) -> [f32; 2] {
        let fade_step = 1.0 / (self.rate as f32 * 0.002).max(1.0);
        if !self.started {
            if self.fade_out_remaining > 0 {
                self.fade_out_remaining -= 1;
                self.fade = (self.fade - fade_step).max(0.0);
                return self.last.map(|sample| sample * self.fade);
            }
            return [0.0; 2];
        }
        let position = self.phase.floor() as usize;
        if position + 1 >= self.frames.len() {
            self.frames.clear();
            self.started = false;
            self.phase = 0.0;
            self.step = 1.0;
            self.fade_out_remaining = (self.rate as usize / 500).max(1);
            self.rebuffers += 1;
            return self.next_frame();
        }
        let left = self.frames[position].samples;
        let right = self.frames[position + 1].samples;
        let fraction = (self.phase - position as f64) as f32;
        self.last = std::array::from_fn(|channel| {
            left[channel] + (right[channel] - left[channel]) * fraction
        });
        self.fade = (self.fade + fade_step).min(1.0);
        let frame = self.last.map(|sample| sample * self.fade);
        self.phase += self.step;
        let consumed = self.phase.floor() as usize;
        for _ in 0..consumed {
            self.frames.pop_front();
        }
        self.phase -= consumed as f64;
        frame
    }

    fn reset_clock(&mut self) {
        self.phase = 0.0;
        self.step = 1.0;
        self.started = false;
        self.fade = 0.0;
        self.fade_out_remaining = 0;
    }

    /// Flush both the callback's local FIFO and frames captured before the route
    /// changed. The next input packet belongs to the newly selected source.
    #[cfg(test)]
    pub(super) fn reset_routing(&mut self, input: &mut rtrb::Consumer<CapturedFrame>) {
        let available = input.slots();
        for _ in 0..available {
            let _ = input.pop();
        }
        self.frames.clear();
        self.last = [0.0; 2];
        self.reset_clock();
    }

    /// A route change invalidates local samples immediately. Ring packets are
    /// filtered by their own key in prepare, so a late old callback cannot leak
    /// microphone samples into the newly selected guitar source.
    pub(super) fn set_source_key(&mut self, source_key: u32) {
        if self.source_key == source_key {
            return;
        }
        self.source_key = source_key;
        self.frames.clear();
        self.last = [0.0; 2];
        self.reset_clock();
    }

    pub(super) fn queued_frames(&self) -> usize {
        self.frames.len()
    }

    pub(super) fn capture_age(&self) -> Duration {
        self.frames
            .front()
            .map_or(Duration::ZERO, |frame| frame.at.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_callback_monitor_survives_stalled_backing_worker_and_independent_clock_drift() {
        for period in [128, 144, 240, 480] {
            for drift in [-0.001, 0.0, 0.001] {
                for phase in [0, period / 4, period * 5 / 8] {
                    let (mut producer, mut consumer) = rtrb::RingBuffer::new(4_800);
                    let mut monitor = CallbackMonitor::new(48_000, 4_800);
                    let capacity = monitor.frames.capacity();
                    let at = std::time::Instant::now();
                    let mut captured = 0;
                    let mut callback = 0;
                    let mut next_input = phase;
                    let mut next_output = period;
                    let quarter = (period / 4) as isize;
                    let jitter = [0, quarter, -quarter, quarter * 2, -quarter, 0];
                    let mut previous = None::<f32>;
                    loop {
                        let time = next_input.min(next_output);
                        if time >= 48_000 * 20 {
                            break;
                        }
                        if next_input <= next_output {
                            for _ in 0..period {
                                let value = (0.5
                                    * (captured as f64 * std::f64::consts::TAU * 440.0 / 48_000.0)
                                        .sin()) as f32;
                                producer
                                    .push(CapturedFrame {
                                        samples: [value, 1e-7],
                                        at,
                                        source_key: 0,
                                    })
                                    .unwrap();
                                captured += 1;
                            }
                            callback += 1;
                            next_input =
                                ((callback * period) as f64 / (1.0 + drift)) as usize + phase;
                            next_input =
                                next_input.saturating_add_signed(jitter[callback % jitter.len()]);
                        } else {
                            // No render worker is called, and backing playback
                            // can remain completely unavailable throughout.
                            monitor.prepare(&mut consumer, period, period, period);
                            for _ in 0..period {
                                let frame = monitor.next_frame();
                                if time > 48_000 {
                                    assert!(
                                        (frame[1] - 1e-7).abs() < 1e-12,
                                        "quiet input gap: period={period}, drift={drift}, phase={phase}, time={time}"
                                    );
                                    if let Some(last) = previous {
                                        assert!((frame[0] - last).abs() < 0.031);
                                    }
                                    previous = Some(frame[0]);
                                }
                            }
                            next_output += period;
                        }
                    }
                    assert_eq!(monitor.rebuffers, 0);
                    assert_eq!(monitor.frames.capacity(), capacity);
                    assert!(monitor.queued_frames() < period * 4 + BLOCK);
                }
            }
        }
    }

    #[test]
    fn delayed_output_packets_do_not_change_the_negotiated_period_or_lose_mic_samples() {
        let period = 480;
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(4_800);
        let mut monitor = CallbackMonitor::new(48_000, 4_800);
        let at = std::time::Instant::now();
        let schedule = [1, 1, 2, 1, 1, 3, 1, 1];
        for cycle in 0..400 {
            let packet = period * schedule[cycle % schedule.len()];
            for _ in 0..packet {
                producer
                    .push(CapturedFrame {
                        samples: [1e-7, -1e-7],
                        at,
                        source_key: 0,
                    })
                    .unwrap();
            }
            monitor.prepare(&mut consumer, packet, period, period);
            for _ in 0..packet {
                let frame = monitor.next_frame();
                if cycle > 20 {
                    assert!((frame[0] - 1e-7).abs() < 1e-12);
                    assert!((frame[1] + 1e-7).abs() < 1e-12);
                }
            }
            assert_eq!(monitor.period, period);
        }
        assert_eq!(monitor.rebuffers, 0);
    }

    #[test]
    fn switching_source_flushes_old_mic_samples_before_playing_input_two() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(4_800);
        let mut monitor = CallbackMonitor::new(48_000, 4_800);
        let at = std::time::Instant::now();
        for _ in 0..1_440 {
            producer
                .push(CapturedFrame {
                    samples: [0.75; 2],
                    at,
                    source_key: 0,
                })
                .unwrap();
        }
        monitor.prepare(&mut consumer, 480, 480, 480);
        for _ in 0..480 {
            monitor.next_frame();
        }
        for _ in 0..480 {
            producer
                .push(CapturedFrame {
                    samples: [0.75; 2],
                    at,
                    source_key: 0,
                })
                .unwrap();
        }
        monitor.reset_routing(&mut consumer);
        assert_eq!(monitor.queued_frames(), 0);
        assert_eq!(consumer.slots(), 0);
        for _ in 0..1_440 {
            producer
                .push(CapturedFrame {
                    samples: [1e-7; 2],
                    at,
                    source_key: 0,
                })
                .unwrap();
        }
        monitor.prepare(&mut consumer, 480, 480, 480);
        for _ in 0..480 {
            let frame = monitor.next_frame();
            assert!(frame.iter().all(|sample| *sample >= 0.0 && *sample <= 1e-7));
        }
    }

    #[test]
    fn late_old_callback_cannot_leak_mic_after_guitar_was_selected() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(4_800);
        let mut monitor = CallbackMonitor::new(48_000, 4_800);
        let at = std::time::Instant::now();
        for _ in 0..1_440 {
            producer
                .push(CapturedFrame {
                    samples: [0.75; 2],
                    at,
                    source_key: 0,
                })
                .unwrap();
        }
        monitor.prepare(&mut consumer, 480, 480, 480);
        for _ in 0..480 {
            monitor.next_frame();
        }
        let queued = monitor.queued_frames();
        monitor.set_source_key(0);
        assert_eq!(
            monitor.queued_frames(),
            queued,
            "Unchanged route/gain edits must not flush monitoring"
        );
        monitor.set_source_key(2);
        assert_eq!(monitor.queued_frames(), 0);
        // A capture callback with old settings can finish after the route
        // changed, even after a new callback's packet has already arrived.
        for key in [0, 2, 0, 2, 2, 0] {
            for _ in 0..480 {
                producer
                    .push(CapturedFrame {
                        samples: if key == 0 { [0.75; 2] } else { [-1e-7; 2] },
                        at,
                        source_key: key,
                    })
                    .unwrap();
            }
        }
        monitor.prepare(&mut consumer, 480, 480, 480);
        for index in 0..480 {
            let frame = monitor.next_frame();
            assert!(
                frame
                    .iter()
                    .all(|sample| *sample <= 0.0 && *sample >= -1e-7)
            );
            if index > 100 {
                assert_eq!(frame, [-1e-7; 2]);
            }
        }
        assert_eq!(monitor.rebuffers, 0);
    }

    #[test]
    fn a_true_capture_interruption_recovers_with_bounded_preallocated_storage() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(4_800);
        let mut monitor = CallbackMonitor::new(48_000, 1_920);
        let capacity = monitor.frames.capacity();
        let at = std::time::Instant::now();
        for _ in 0..1_440 {
            producer
                .push(CapturedFrame {
                    samples: [0.25; 2],
                    at,
                    source_key: 0,
                })
                .unwrap();
        }
        monitor.prepare(&mut consumer, 480, 480, 480);
        for _ in 0..2_400 {
            monitor.next_frame();
        }
        assert_eq!(monitor.rebuffers, 1);
        for _ in 0..4_800 {
            producer
                .push(CapturedFrame {
                    samples: [0.25; 2],
                    at,
                    source_key: 0,
                })
                .unwrap();
        }
        monitor.prepare(&mut consumer, 480, 480, 480);
        for _ in 0..480 {
            monitor.next_frame();
        }
        assert!(monitor.queued_frames() <= monitor.capacity);
        assert_eq!(monitor.frames.capacity(), capacity);
        assert!((monitor.next_frame()[0] - 0.25).abs() < 1e-6);
    }
}
