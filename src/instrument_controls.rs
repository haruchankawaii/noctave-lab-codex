//! Host-side note handling for instruments whose native release control does
//! not apply to the selected patch. Holding a note-off keeps the real sampler
//! voice alive; it cannot recreate a sample that has already decayed to silence.
use crate::plugins::PluginNoteEvent;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_HOLD_MS: f64 = 5_000.0;
const MAX_PENDING_RELEASES: usize = 2_048;

fn default_hold_ms() -> f64 {
    500.0
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostReleaseSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_hold_ms")]
    pub hold_ms: f64,
}

impl Default for HostReleaseSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            hold_ms: default_hold_ms(),
        }
    }
}

impl HostReleaseSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.hold_ms.is_finite() || !(0.0..=MAX_HOLD_MS).contains(&self.hold_ms) {
            return Err("DAW note hold must be between 0 and 5000 milliseconds".into());
        }
        Ok(())
    }

    /// Preserve legacy cache fingerprints when the extension cannot change
    /// timing. Serialization uses is_default so bypass retains a custom time.
    pub fn is_bypassed(&self) -> bool {
        !self.enabled || self.hold_ms == 0.0
    }

    pub fn hold_seconds(&self) -> f64 {
        if self.is_bypassed() {
            0.0
        } else {
            self.hold_ms / 1_000.0
        }
    }
}

#[derive(Clone, Copy)]
struct DelayedOff {
    received_frame: u64,
    event: PluginNoteEvent,
    note_id: i32,
}

/// A monotonic DSP-frame clock also advances during stopped keyboard audition,
/// when the transport's sample position deliberately remains unchanged.
pub(crate) struct NoteOffDelay {
    frame: u64,
    pending: Vec<DelayedOff>,
    input: Vec<(PluginNoteEvent, i32, usize)>,
}

impl Default for NoteOffDelay {
    fn default() -> Self {
        Self {
            frame: 0,
            pending: Vec::with_capacity(MAX_PENDING_RELEASES),
            input: Vec::with_capacity(256),
        }
    }
}

impl NoteOffDelay {
    /// Input has the same validation rules as PluginInstrument. The caller
    /// retains the output allocation and sends its events through the ordinary
    /// identified-note path, which still owns the active voice bookkeeping.
    pub(crate) fn schedule<I>(
        &mut self,
        events: I,
        frames: usize,
        sample_rate: f64,
        settings: &HostReleaseSettings,
        output: &mut Vec<(PluginNoteEvent, i32)>,
    ) -> Result<(), String>
    where
        I: Iterator<Item = (PluginNoteEvent, i32)> + Clone,
    {
        settings.validate()?;
        if frames == 0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err("DAW note hold needs a positive block and sample rate".into());
        }
        for (event, note_id) in events.clone() {
            if event.note > 127
                || event.offset >= frames
                || !event.velocity.is_finite()
                || !(0.0..=1.0).contains(&event.velocity)
                || note_id < -1
            {
                return Err("Invalid note event for DAW note hold".into());
            }
        }
        output.clear();
        if settings.is_bypassed() && self.pending.is_empty() {
            // Disabled behavior, including simultaneous-event ordering, remains
            // exactly the original host behavior.
            output.extend(events);
            self.frame = self.frame.saturating_add(frames as u64);
            return Ok(());
        }

        let hold_frames = (settings.hold_seconds() * sample_rate).round() as u64;
        self.input.clear();
        self.input.extend(
            events
                .enumerate()
                .map(|(order, (event, id))| (event, id, order)),
        );
        self.input
            .sort_unstable_by_key(|(event, _, order)| (event.offset, *order));
        for index in 0..self.input.len() {
            let (event, note_id, _) = self.input[index];
            let now = self.frame.saturating_add(event.offset as u64);
            self.emit_due(now, hold_frames, output);
            if event.on && event.velocity > 0.0 {
                // A repeated piano key starts a distinct attack. End only old
                // delayed tails, before the new attack; still-held same-pitch
                // voices from another live/timeline source are untouched.
                let mut index = 0;
                while index < self.pending.len() {
                    let pending = self.pending[index];
                    if pending.event.note == event.note
                        || (note_id >= 0 && pending.note_id == note_id)
                    {
                        let pending = self.pending.remove(index);
                        output.push((
                            PluginNoteEvent {
                                offset: event.offset,
                                ..pending.event
                            },
                            pending.note_id,
                        ));
                    } else {
                        index += 1;
                    }
                }
                output.push((event, note_id));
            } else if hold_frames == 0 {
                output.push((event, note_id));
            } else {
                // An identified voice owns one release. A duplicate note-off
                // must not extend its hold or release a newer voice twice.
                if note_id >= 0
                    && self.pending.iter().any(|pending| {
                        pending.note_id == note_id && pending.event.note == event.note
                    })
                {
                    continue;
                }
                if self.pending.len() == MAX_PENDING_RELEASES {
                    // Bound pathological polyphony without dropping a release
                    // and leaving an orphaned sampler voice indefinitely.
                    let earliest = self.pending.remove(0);
                    output.push((
                        PluginNoteEvent {
                            offset: event.offset,
                            ..earliest.event
                        },
                        earliest.note_id,
                    ));
                }
                self.pending.push(DelayedOff {
                    received_frame: now,
                    event: PluginNoteEvent {
                        on: false,
                        velocity: 0.0,
                        offset: 0,
                        ..event
                    },
                    note_id,
                });
            }
        }
        // Blocks are half-open: a release exactly on the next boundary belongs
        // to offset zero of the following block, never offset == frames.
        let end = self.frame.saturating_add(frames as u64);
        self.emit_due(end.saturating_sub(1), hold_frames, output);
        self.frame = end;
        Ok(())
    }

    fn emit_due(&mut self, until: u64, hold_frames: u64, output: &mut Vec<(PluginNoteEvent, i32)>) {
        // Received frames are monotonically ordered. A single setting applies
        // to the whole block, so recomputing deadlines retains this ordering.
        let due = self
            .pending
            .partition_point(|pending| pending.received_frame.saturating_add(hold_frames) <= until);
        for pending in self.pending.drain(..due) {
            let offset = pending
                .received_frame
                .saturating_add(hold_frames)
                .saturating_sub(self.frame) as usize;
            output.push((
                PluginNoteEvent {
                    offset,
                    ..pending.event
                },
                pending.note_id,
            ));
        }
    }

    /// Append immediate releases before changing settings or bypassing. Raw
    /// delivery must bypass this scheduler. Other held voices are unaffected.
    pub(crate) fn drain_pending(&mut self, output: &mut Vec<(PluginNoteEvent, i32)>) {
        output.extend(self.pending.drain(..).map(|pending| {
            (
                PluginNoteEvent {
                    offset: 0,
                    ..pending.event
                },
                pending.note_id,
            )
        }));
    }

    /// Clip edits release these voices immediately through the normal raw path.
    pub(crate) fn cancel_voices(&mut self, ids: &HashSet<i32>) {
        self.pending
            .retain(|pending| !ids.contains(&pending.note_id));
    }

    /// Stop/seek/panic already send raw note-offs for every active voice.
    pub(crate) fn clear(&mut self) {
        self.pending.clear();
        self.input.clear();
        self.frame = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(note: u8, on: bool, offset: usize) -> PluginNoteEvent {
        PluginNoteEvent {
            note,
            on,
            velocity: if on { 0.8 } else { 0.0 },
            offset,
        }
    }

    fn settings(ms: f64) -> HostReleaseSettings {
        HostReleaseSettings {
            enabled: true,
            hold_ms: ms,
        }
    }

    fn events(output: &[(PluginNoteEvent, i32)]) -> Vec<(u8, bool, usize, i32)> {
        output
            .iter()
            .map(|(event, id)| (event.note, event.on, event.offset, *id))
            .collect()
    }

    #[test]
    fn settings_default_bypass_and_validate_real_milliseconds() {
        let default = HostReleaseSettings::default();
        assert!(!default.enabled);
        assert_eq!(default.hold_ms, 500.0);
        assert!(default.is_default());
        assert!(default.is_bypassed());
        assert_eq!(default.hold_seconds(), 0.0);
        assert!(settings(0.0).is_bypassed());
        assert_eq!(settings(5_000.0).hold_seconds(), 5.0);
        for ms in [f64::NAN, f64::INFINITY, -0.1, 5_000.1] {
            assert!(settings(ms).validate().is_err());
        }
        let restored: HostReleaseSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(restored, default);
        let bypassed_custom = HostReleaseSettings {
            enabled: false,
            hold_ms: 750.0,
        };
        assert!(bypassed_custom.is_bypassed());
        assert!(!bypassed_custom.is_default());
        let restored: HostReleaseSettings =
            serde_json::from_str(&serde_json::to_string(&bypassed_custom).unwrap()).unwrap();
        assert_eq!(restored, bypassed_custom);
    }

    #[test]
    fn bypass_is_identical_including_original_tie_and_input_order() {
        let mut delay = NoteOffDelay::default();
        let input = [(event(60, true, 12), 1), (event(60, false, 12), 1)];
        let mut output = Vec::new();
        delay
            .schedule(
                input.into_iter(),
                16,
                1_000.0,
                &HostReleaseSettings::default(),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), events(&input));
    }

    #[test]
    fn release_uses_processed_frames_and_exact_half_open_boundary() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(60, true, 0), 1), (event(60, false, 4), 1)].into_iter(),
                8,
                1_000.0,
                &settings(12.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), vec![(60, true, 0, 1)]);
        delay
            .schedule(std::iter::empty(), 8, 1_000.0, &settings(12.0), &mut output)
            .unwrap();
        assert!(output.is_empty());
        // No transport/sample-position input is needed, so this equally covers
        // stopped keyboard audition and playing/offline blocks.
        delay
            .schedule(std::iter::empty(), 5, 1_000.0, &settings(12.0), &mut output)
            .unwrap();
        assert_eq!(events(&output), vec![(60, false, 0, 1)]);
    }

    #[test]
    fn repeated_pitch_releases_old_tail_before_new_attack() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [
                    (event(60, true, 0), 1),
                    (event(60, true, 1), 77), // Another source is still held.
                    (event(60, false, 2), 1),
                    (event(60, true, 6), 2),
                ]
                .into_iter(),
                10,
                1_000.0,
                &settings(100.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(
            events(&output),
            vec![
                (60, true, 0, 1),
                (60, true, 1, 77),
                (60, false, 6, 1),
                (60, true, 6, 2),
            ]
        );
    }

    #[test]
    fn duplicate_off_does_not_extend_deadline_and_zero_velocity_on_is_off() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        let mut zero = event(60, true, 2);
        zero.velocity = 0.0;
        delay
            .schedule(
                [(zero, 1), (event(60, false, 4), 1)].into_iter(),
                16,
                1_000.0,
                &settings(10.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), vec![(60, false, 12, 1)]);
    }

    #[test]
    fn flush_edit_and_panic_do_not_leave_stale_releases() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(60, false, 0), 1), (event(64, false, 1), 2)].into_iter(),
                8,
                1_000.0,
                &settings(100.0),
                &mut output,
            )
            .unwrap();
        delay.cancel_voices(&HashSet::from([1]));
        delay.drain_pending(&mut output);
        assert_eq!(events(&output), vec![(64, false, 0, 2)]);
        delay
            .schedule(
                [(event(67, false, 0), 3)].into_iter(),
                8,
                1_000.0,
                &settings(100.0),
                &mut output,
            )
            .unwrap();
        delay.clear();
        delay
            .schedule(
                std::iter::empty(),
                256,
                1_000.0,
                &settings(100.0),
                &mut output,
            )
            .unwrap();
        assert!(output.is_empty());
    }

    #[test]
    fn unsorted_input_and_different_release_times_remain_chronological() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(64, false, 6), 2), (event(60, false, 1), 1)].into_iter(),
                10,
                1_000.0,
                &settings(5.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), vec![(60, false, 6, 1)]);
        delay
            .schedule(std::iter::empty(), 4, 1_000.0, &settings(5.0), &mut output)
            .unwrap();
        assert_eq!(events(&output), vec![(64, false, 1, 2)]);
    }

    #[test]
    fn real_sample_rate_and_variable_blocks_deliver_exact_requested_hold() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(60, false, 17), 1)].into_iter(),
                128,
                48_000.0,
                &settings(500.0),
                &mut output,
            )
            .unwrap();
        for frames in [4_096, 8_192, 8_192, 3_408] {
            delay
                .schedule(
                    std::iter::empty(),
                    frames,
                    48_000.0,
                    &settings(500.0),
                    &mut output,
                )
                .unwrap();
            assert!(output.is_empty());
        }
        // 24016 frames have elapsed; note-off17 +hold24000 is frame24017.
        delay
            .schedule(
                std::iter::empty(),
                3,
                48_000.0,
                &settings(500.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), vec![(60, false, 1, 1)]);
    }

    #[test]
    fn invalid_input_preserves_pending_release_for_next_valid_block() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(60, false, 0), 1)].into_iter(),
                8,
                1_000.0,
                &settings(10.0),
                &mut output,
            )
            .unwrap();
        assert!(
            delay
                .schedule(
                    [(event(64, true, 8), 2)].into_iter(),
                    8,
                    1_000.0,
                    &settings(10.0),
                    &mut output,
                )
                .is_err()
        );
        delay
            .schedule(std::iter::empty(), 8, 1_000.0, &settings(10.0), &mut output)
            .unwrap();
        assert_eq!(events(&output), vec![(60, false, 2, 1)]);
    }

    #[test]
    fn increasing_enabled_hold_extends_pending_tail_from_original_key_release() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(60, false, 17), 1)].into_iter(),
                100,
                1_000.0,
                &settings(500.0),
                &mut output,
            )
            .unwrap();
        assert!(output.is_empty());
        delay
            .schedule(
                std::iter::empty(),
                1_400,
                1_000.0,
                &settings(1_500.0),
                &mut output,
            )
            .unwrap();
        assert!(output.is_empty(), "Dragging right must not cut the tail");
        delay
            .schedule(
                std::iter::empty(),
                18,
                1_000.0,
                &settings(1_500.0),
                &mut output,
            )
            .unwrap();
        // The deadline is 17 + 1500, independent of the edit at frame100.
        assert_eq!(events(&output), vec![(60, false, 17, 1)]);
    }

    #[test]
    fn shortening_enabled_hold_releases_overdue_tail_at_next_block_start_only() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        delay
            .schedule(
                [(event(64, true, 0), 99), (event(60, false, 17), 1)].into_iter(),
                500,
                1_000.0,
                &settings(1_500.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), vec![(64, true, 0, 99)]);
        delay
            .schedule(
                std::iter::empty(),
                128,
                1_000.0,
                &settings(100.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(events(&output), vec![(60, false, 0, 1)]);
        delay
            .schedule(
                std::iter::empty(),
                2_000,
                1_000.0,
                &settings(100.0),
                &mut output,
            )
            .unwrap();
        assert!(output.is_empty(), "Neither duplicate nor held-key releases");
    }

    #[test]
    fn overload_is_bounded_and_every_queued_off_is_eventually_emitted() {
        let mut delay = NoteOffDelay::default();
        let mut output = Vec::new();
        let count = MAX_PENDING_RELEASES + 9;
        delay
            .schedule(
                (0..count).map(|id| (event(60, false, 0), id as i32)),
                1,
                1_000.0,
                &settings(5_000.0),
                &mut output,
            )
            .unwrap();
        assert_eq!(delay.pending.len(), MAX_PENDING_RELEASES);
        assert_eq!(output.len(), 9);
        delay.drain_pending(&mut output);
        assert_eq!(output.len(), count);
        assert!(delay.pending.is_empty());
    }
}
