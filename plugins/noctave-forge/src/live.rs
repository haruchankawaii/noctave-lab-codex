//! Per-instance MIDI controller assignments. CC 128 denotes an empty slot.
use crate::*;
use std::{sync::atomic::Ordering, time::Instant};
pub const UNBOUND: u8 = 128;
pub const TARGETS: [(usize, &str); 32] = [
    (98, "Morph"),
    (VOLUME, "Volume"),
    (91, "Wet"),
    (1, "Scene select"),
    (DROP, "Drop Tune"),
    (HOWL, "Feedback"),
    (BOOST, "Boost"),
    (SKIP, "Skip pedal 1"),
    (SKIP + 1, "Skip pedal 2"),
    (SKIP + 2, "Skip pedal 3"),
    (SKIP + 3, "Skip pedal 4"),
    (14, "Bypass"),
    (8, "Space"),
    (SWITCH, "Scene A"),
    (SWITCH + 1, "Scene B"),
    (SWITCH + 2, "Scene C"),
    (SWITCH + 3, "Scene D"),
    (2, "Gain A"),
    (85, "Gain B"),
    (17, "Amp blend"),
    (3, "Body"),
    (4, "Clarity"),
    (5, "Air"),
    (6, "Tight"),
    (7, "Width"),
    (28, "Bass"),
    (29, "Middle"),
    (30, "Treble"),
    (31, "Presence"),
    (72, "Delay mix"),
    (MATCH, "Tone match"),
    (56, "Doubler mix"),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MidiMap([u8; TARGETS.len()]);
impl Default for MidiMap {
    fn default() -> Self {
        let mut a = [UNBOUND; TARGETS.len()];
        a[..17].copy_from_slice(&[
            1, 7, 11, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 80, 81, 82, 83,
        ]);
        Self(a)
    }
}
impl MidiMap {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub fn valid(&self) -> bool {
        self.0
            .iter()
            .enumerate()
            .all(|(i, &cc)| cc == UNBOUND || cc < 128 && !self.0[..i].contains(&cc))
    }
    pub fn cc(&self, i: usize) -> u8 {
        self.0[i]
    }
    pub fn assign(&mut self, i: usize, cc: u8) -> bool {
        if i >= TARGETS.len() || cc > UNBOUND {
            return false;
        }
        if cc != UNBOUND
            && let Some(prev) = self.0.iter().position(|&x| x == cc)
        {
            self.0[prev] = UNBOUND;
        }
        self.0[i] = cc;
        true
    }
    pub fn mapping(&self, p: &Patch, ch: u8, cc: u8) -> Option<usize> {
        if cc >= 128 || ch >= 16 {
            return None;
        }
        if p.ix(MIDI) == 0 {
            return match cc {
                1 => Some(98),
                11 => Some(91),
                _ => None,
            };
        }
        if !accept(p, ch) {
            return None;
        }
        self.0.iter().position(|&n| n == cc).map(|i| TARGETS[i].0)
    }
    pub fn apply(&self, p: &mut Patch, ch: u8, cc: u8, value: u8) -> bool {
        if !accept(p, ch) || value > 127 {
            return false;
        }
        let Some(id) = self.mapping(p, ch, cc) else {
            return false;
        };
        let before = *p;
        set_parameter(p, id, value as f32 / 127.) && before != *p
    }
}
fn accept(p: &Patch, ch: u8) -> bool {
    ch < 16 && p.ix(MIDI) != 0 && (p.ix(CHANNEL) == 0 || p.ix(CHANNEL) == ch as usize + 1)
}
// Only control-thread callbacks touch this latch. Ignore channel-mode CCs
// during learn so a transport reset cannot silently claim a footswitch.
fn millis() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}
impl Monitor {
    pub(crate) fn arm_cc(&self) {
        self.learn.store((millis() + 12000) << 8, Ordering::Release);
    }
    pub(crate) fn cancel_cc(&self) {
        self.learn.store(0, Ordering::Release);
    }
    pub(crate) fn take_cc(&self) -> Result<Option<u8>, ()> {
        let state = self.learn.load(Ordering::Acquire);
        if state & 255 != 0 {
            self.cancel_cc();
            return Ok(Some(((state & 255) - 1) as u8));
        }
        if state >> 8 <= millis() {
            self.cancel_cc();
            Err(())
        } else {
            Ok(None)
        }
    }
    pub(crate) fn receive_cc(&self, p: &Patch, ch: u8, cc: u8) -> bool {
        let a = self.learn.load(Ordering::Acquire);
        if a == 0 || a & 255 != 0 || cc >= 120 || !accept(p, ch) || a >> 8 <= millis() {
            return false;
        }
        self.learn
            .compare_exchange(
                a,
                a | u64::from(cc + 1),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
}
pub fn live_control(id: u128, p: &mut Patch, files: &Assets, ch: u8, cc: u8, value: u8) -> bool {
    if !accept(p, ch) || value > 127 {
        return false;
    }
    if crate::analysis::connected(id).is_some_and(|m| m.receive_cc(p, ch, cc)) {
        return false;
    }
    files.midi.apply(p, ch, cc, value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learn_filters_channel_and_mode_and_preserves_other_rigs() {
        let mut p = Patch::defaults();
        p.put(MIDI, 1.);
        p.put(CHANNEL, 3.);
        let mut f = Assets::default();
        let m = monitor(2768);
        m.arm_cc();
        assert!(!live_control(2768, &mut p, &f, 1, 65, 91));
        assert!(!live_control(2768, &mut p, &f, 2, 123, 0));
        assert!(!live_control(2769, &mut p, &f, 2, 65, 0));
        assert_eq!(m.take_cc(), Ok(None));
        let old = p;
        assert!(!live_control(2768, &mut p, &f, 2, 7, 0));
        assert_eq!(m.take_cc(), Ok(Some(7)));
        assert_eq!(old, p);
        assert!(f.midi.assign(17, 7));
        assert_eq!(f.midi.cc(1), UNBOUND);
        assert!(live_control(2768, &mut p, &f, 2, 7, 92));
        assert_eq!(p.0[2], 92. / 127.);
        assert_eq!(p.0[VOLUME], old.0[VOLUME]);
        assert_eq!(
            serde_json::from_slice::<Assets>(&serde_json::to_vec(&f).unwrap()).unwrap(),
            f
        );
        assert!(f.midi.assign(17, UNBOUND));
        assert!(!live_control(2768, &mut p, &f, 2, 7, 25));
        assert_eq!(mapping(&p, 2, 7), Some(VOLUME));
    }
}
