use std::{io, sync::Arc};

use crate::{
    bank::{Bank, FRETS, LOOP_FADE, OPEN, RATE, Sample},
    effects::{Amp, AmpMode, AmpSettings, Space},
    patch::{P, Patch},
};

const STRINGS: usize = OPEN.len();
const TAILS: usize = STRINGS * 2;
const FIRST_SWITCH: i16 = 12;
const MODE_COUNT: i16 = 8;

#[derive(Clone, Copy)]
struct Tap {
    sample: Sample,
    phase: f64,
    step: f64,
    delay: u32,
    loop_level: f32,
    crossfade_gain: f32,
}

impl Tap {
    fn next(&mut self, bank: &Bank, speed: f64, sustain: bool) -> Option<f32> {
        if self.delay > 0 {
            self.delay -= 1;
            return Some(0.0);
        }
        let mut sample = bank.read(self.sample, self.phase)?;
        let end = self.sample.loop_end as f64;
        let level = self.loop_level;
        if sustain && end > 0.0 && self.phase < end {
            let start = self.sample.loop_start as f64;
            let span = end - start;
            let fade = end - LOOP_FADE as f64;
            if self.phase > fade {
                let mix = ((self.phase - fade) / LOOP_FADE as f64) as f32;
                let next = bank.read(self.sample, self.phase - span).unwrap_or(0.0);
                sample = sample * (1.0 - mix) + next * mix * self.crossfade_gain;
            }
            self.phase += self.step * speed;
            if self.phase >= end {
                self.phase -= span;
                self.loop_level *= self.crossfade_gain;
            }
        } else {
            self.phase += self.step * speed;
        }
        // Both sides of the seam use the previous loop's gain. The new gain
        // applies from the wrapped sample onwards.
        Some(sample * level)
    }
}

#[derive(Clone, Copy)]
struct Key {
    note: i16,
    channel: i16,
    id: i32,
    velocity: f32,
    tuning: f32,
}

impl Key {
    fn matches(self, note: i16, channel: i16, id: i32) -> bool {
        self.channel == channel
            && if id >= 0 {
                self.id == id
            } else {
                self.note == note
            }
    }
}

#[derive(Clone, Copy)]
struct Voice {
    key: Key,
    anchor: Option<Key>,
    fret: usize,
    mode: usize,
    gain: f32,
    decay: f32,
    level: f32,
    envelope: f32,
    attack: f32,
    hold: u32,
    held: bool,
    released: bool,
    first: Tap,
    second: Option<Tap>,
}

impl Voice {
    fn render(&mut self, bank: &Bank, speed: f64, settings: &Settings) -> Option<[f32; 2]> {
        if self.envelope < 0.0001 {
            return None;
        }
        if !self.held && !self.released {
            self.hold = self.hold.saturating_sub(1);
            if self.hold == 0 && !settings.pedal {
                self.decay = self.decay.min(settings.release);
                self.released = true;
            }
        }
        let sustain = settings.extend || (!self.released && !self.held);
        let a = self.first.next(bank, speed, sustain);
        let b = self
            .second
            .as_mut()
            .and_then(|tap| tap.next(bank, speed, sustain));
        if a.is_none() && b.is_none() {
            return None;
        }
        if self.first.phase > 0.0 {
            self.level = (self.level + self.attack).min(1.0);
            self.envelope *= self.decay;
        }
        let mono = a.unwrap_or(0.0);
        let right = if self.second.is_some() {
            b.unwrap_or(0.0)
        } else {
            mono
        };
        let gain = self.gain * self.level * self.envelope;
        Some([mono * gain, right * gain])
    }
}

#[derive(Clone, Copy)]
struct Settings {
    amp: AmpSettings,
    output: f32,
    mode: usize,
    tuning: [i16; STRINGS],
    position: i16,
    strum: f32,
    pickup: usize,
    width: f32,
    echo: f32,
    space: f32,
    release: f32,
    hold: u32,
    pedal: bool,
    extend: bool,
    legato: bool,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let tuning = [
            OPEN,
            [38, 43, 48, 53, 57, 62],
            [38, 45, 50, 55, 59, 64],
            [36, 43, 48, 53, 57, 62],
            [35, 42, 47, 52, 56, 61],
        ];
        let amp = AmpMode::from_index(patch.plain(P::Amp) as usize);
        let release_ms = patch.plain(P::Release);
        let hold = (patch.plain(P::SustainHold) * rate * 0.001).round() as u32;
        let pedal = patch.unit(P::Pedal) >= 0.5;
        Self {
            amp: AmpSettings::new(
                amp,
                patch.unit(P::Drive),
                patch.plain(P::Tone) / 100.0,
                rate,
            ),
            output: 10.0_f32.powf(patch.plain(P::Output) / 20.0),
            mode: patch.plain(P::Mode) as usize,
            tuning: tuning[patch.plain(P::Tuning) as usize],
            position: [0, 5, 9, 12][patch.plain(P::Position) as usize],
            strum: patch.plain(P::Strum),
            pickup: patch.plain(P::Pickup) as usize,
            width: patch.unit(P::Width),
            echo: patch.plain(P::Delay) / 100.0,
            space: patch.unit(P::Space),
            release: decay(rate, release_ms),
            hold,
            pedal,
            extend: pedal || hold > 0 || release_ms > 600.0,
            legato: patch.plain(P::Legato) >= 1.0,
        }
    }
}

pub struct Guitar {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    voices: [Option<Voice>; STRINGS],
    tails: [Option<Voice>; TAILS],
    switch: Option<usize>,
    pick: [u32; STRINGS],
    bend: f32,
    mod_wheel: f32,
    vibrato: f32,
    smooth: f32,
    choke: [f32; 2],
    amp: Amp,
    space: Space,
}

impl Guitar {
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        let patch = Patch::from_program(0);
        Self {
            patch,
            bank,
            rate,
            settings: Settings::new(patch, rate),
            voices: [None; STRINGS],
            tails: [None; TAILS],
            switch: None,
            pick: [0; STRINGS],
            bend: 0.0,
            mod_wheel: 0.0,
            vibrato: 0.0,
            smooth: 1.0 - (-1.0 / (0.004 * rate)).exp(),
            choke: [decay(rate, 162.0), decay(rate, 65.0)],
            amp: Amp::new(rate),
            space: Space::new(rate),
        }
    }

    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        let patch = self.patch;
        *self = Self::new(Arc::clone(&self.bank), rate);
        self.load_patch(patch);
        Ok(())
    }

    pub fn reset(&mut self) {
        self.voices.fill(None);
        self.tails.fill(None);
        self.switch = None;
        self.pick.fill(0);
        self.bend = self.target_bend();
        self.mod_wheel = self.patch.unit(P::Wheel);
        self.vibrato = 0.0;
        self.amp.reset();
        self.space.reset();
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.settings = Settings::new(patch, self.rate);
        self.switch = None;
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if !self.patch.apply(id, value) {
            return;
        }
        if id != P::Bend as usize && id != P::Wheel as usize {
            self.settings = Settings::new(self.patch, self.rate);
        }
        if id == P::Mode as usize || id == P::Program as usize {
            self.switch = None
        }
    }

    fn target_bend(&self) -> f32 {
        let plain = self.patch.plain(P::Bend);
        if plain.abs() < 0.00015 { 0.0 } else { plain }
    }

    fn place(&self, key: i16, harmonic: bool) -> Option<(usize, usize)> {
        if harmonic && let Some(string) = self.settings.tuning.iter().position(|&open| key == open)
        {
            return Some((string, 0));
        }
        let active = self
            .voices
            .iter()
            .flatten()
            .filter(|voice| voice.held && voice.fret > 0);
        let (sum, fretted) = active.fold((0, 0), |(sum, count), voice| {
            (sum + voice.fret as i16, count + 1)
        });
        let preferred = self.settings.position;
        let hand = if fretted == 0 {
            preferred
        } else {
            sum / fretted
        };
        self.settings
            .tuning
            .iter()
            .enumerate()
            .filter_map(|(string, &open)| {
                let fret = key - open;
                if !(0..FRETS as i16).contains(&fret) {
                    return None;
                }
                let occupied =
                    self.voices[string].is_some_and(|voice| voice.held && voice.key.note != key);
                let fret_cost = if fret == 0 && preferred == 0 {
                    0
                } else {
                    (fret - preferred).abs() * 2
                };
                let stretch = if fret == 0 {
                    0
                } else {
                    ((fret - hand).abs() - 4).max(0)
                };
                Some((
                    fret_cost + stretch * 3 + i16::from(occupied) * 62,
                    string,
                    fret as usize,
                ))
            })
            .min()
            .map(|(_, string, fret)| (string, fret))
    }

    pub fn note_on(&mut self, key: i16, channel: i16, id: i32, velocity: f32, tuning: f32) {
        if !velocity.is_finite() || !(0..=127).contains(&key) {
            return;
        }
        if velocity <= 0.0 {
            self.note_off(key, channel, id);
            return;
        }
        if (FIRST_SWITCH..FIRST_SWITCH + MODE_COUNT).contains(&key) {
            self.switch = Some((key - FIRST_SWITCH) as usize);
            return;
        }
        let mode = self.switch.unwrap_or(self.settings.mode);
        let note = Key {
            note: key,
            channel,
            id,
            velocity: velocity.min(1.0),
            tuning,
        };
        if mode == 0
            && self.settings.legato
            && let Some((string, from)) = self.legato_source(note)
        {
            let fret = (key - self.settings.tuning[string]) as usize;
            self.trigger(
                note,
                string,
                fret,
                mode,
                Some((from.key, from.anchor.or(Some(from.key)))),
            );
            return;
        }
        let Some((string, fret)) = self.place(key, mode >= 4) else {
            return;
        };
        self.trigger(note, string, fret, mode, None);
    }

    fn legato_source(&self, key: Key) -> Option<(usize, Voice)> {
        let mut held = self
            .voices
            .iter()
            .enumerate()
            .filter_map(|(string, voice)| voice.filter(|v| v.held).map(|voice| (string, voice)));
        let (string, from) = held.next()?;
        let fret = key.note - self.settings.tuning[string];
        (held.next().is_none()
            && from.key.channel == key.channel
            && from.mode == 0
            && (1..=3).contains(&key.note.abs_diff(from.key.note))
            && (0..FRETS as i16).contains(&fret)
            && from.first.phase >= f64::from(RATE * 0.018))
        .then_some((string, from))
    }

    fn trigger(
        &mut self,
        key: Key,
        string: usize,
        fret: usize,
        mode: usize,
        transition: Option<(Key, Option<Key>)>,
    ) {
        if let Some(mut muted) = self.voices[string]
            .take()
            .filter(|voice| voice.first.delay == 0)
        {
            muted.released = true;
            muted.held = false;
            muted.decay = decay(self.rate, if transition.is_some() { 45.0 } else { 24.0 });
            let tail = self
                .tails
                .iter()
                .position(Option::is_none)
                .unwrap_or(string);
            self.tails[tail] = Some(muted);
        }
        let choice = match mode {
            0 => 0,
            1..=3 => 1,
            4 | 6 => 3,
            5 => 2,
            _ => 4,
        };
        let articulated_fret = if mode >= 4 { 0 } else { fret };
        let target = f64::from(key.note - OPEN[string]);
        let tuning = if key.tuning.is_finite() {
            f64::from(key.tuning.clamp(-100.0, 100.0)) * 0.01
        } else {
            0.0
        };
        let shift = if mode == 4 { 12.0 } else { 0.0 };
        let rr = (self.pick[string] % 4) as usize;
        self.pick[string] = self.pick[string].wrapping_add(1);
        let strum = self.settings.strum;
        let position = if strum < 0.0 {
            STRINGS - string - 1
        } else {
            string
        };
        let delay = if transition.is_some() {
            0
        } else {
            (strum.abs() * position as f32 * self.rate / 1000.0) as u32
        };
        let tap = |pickup, extra: f64, delay| {
            let recording = transition
                .and_then(|(from, _)| self.bank.legato(pickup, key.note > from.note, string, fret));
            let sample = recording
                .unwrap_or_else(|| self.bank.sample(pickup, choice, string, articulated_fret));
            let semitones: f64 = target - sample.fret as f64 + tuning + shift + extra;
            let phase = if transition.is_some() && recording.is_none() {
                // A smooth entry into the sustained part if a nearby recorded
                // transition is unavailable for this string and direction.
                f64::from(RATE * 0.041)
            } else {
                [0.0, 3.0, 1.0, 5.0][rr]
            };
            Tap {
                sample,
                phase,
                step: f64::from(RATE / self.rate) * (semitones / 12.0).exp2() * sample.tune,
                delay,
                loop_level: 1.0,
                crossfade_gain: sample.loop_gain,
            }
        };
        let stereo = self.settings.pickup == 2;
        let first = tap(
            usize::from(self.settings.pickup == 1),
            [0.0, 0.012, -0.009, 0.006][rr],
            delay,
        );
        let second = stereo.then(|| {
            let separation = if transition.is_some() {
                (self.rate * 0.0022) as u32
            } else {
                ([4.1, 6.7, 3.3, 8.1][rr] * self.rate / 1000.0) as u32
            };
            tap(1, [-0.025, -0.012, 0.018, -0.032][rr], delay + separation)
        });
        let gain = key.velocity.powf(1.22)
            * [1.0, 0.975, 0.992, 0.983][rr]
            * if mode >= 4 {
                0.84
            } else if transition.is_some() {
                0.86
            } else {
                1.0
            };
        let decay = match mode {
            2 => self.choke[0],
            3 => self.choke[1],
            _ => 1.0,
        };
        self.voices[string] = Some(Voice {
            key,
            anchor: transition.and_then(|(_, anchor)| anchor),
            fret,
            mode,
            gain,
            level: 0.0,
            decay,
            envelope: 1.0,
            attack: 1.0 / (self.rate * if transition.is_some() { 0.008 } else { 0.0004 }),
            hold: 0,
            held: true,
            released: false,
            first,
            second,
        });
    }

    pub fn note_off(&mut self, key: i16, channel: i16, id: i32) {
        for voice in self.voices.iter_mut().flatten() {
            if voice
                .anchor
                .is_some_and(|anchor| anchor.matches(key, channel, id))
            {
                voice.anchor = None;
            }
        }
        let Some(string) = self.voices.iter().position(|voice| {
            voice.is_some_and(|voice| voice.held && voice.key.matches(key, channel, id))
        }) else {
            return;
        };
        let mut voice = self.voices[string].take().unwrap();
        if voice.first.delay > 0 {
            return;
        }
        if let Some(anchor) = voice.anchor.filter(|_| self.settings.legato) {
            let fret = anchor.note - self.settings.tuning[string];
            if (0..FRETS as i16).contains(&fret) {
                self.voices[string] = Some(voice);
                self.trigger(
                    Key {
                        velocity: voice.key.velocity,
                        ..anchor
                    },
                    string,
                    fret as usize,
                    0,
                    Some((voice.key, None)),
                );
                return;
            }
        }
        voice.held = false;
        voice.anchor = None;
        if voice.mode == 0 {
            voice.hold = self.settings.hold;
        }
        if voice.hold == 0 && (!self.settings.pedal || (1..=3).contains(&voice.mode)) {
            voice.decay = voice.decay.min(self.settings.release);
            voice.released = true;
        }
        self.voices[string] = Some(voice);
    }

    pub fn sample(&mut self) -> [f32; 2] {
        self.bend += self.smooth * (self.target_bend() - self.bend);
        self.mod_wheel += self.smooth * (self.patch.unit(P::Wheel) - self.mod_wheel);
        self.vibrato += 5.1 / self.rate;
        if self.vibrato >= 1.0 {
            self.vibrato -= 1.0
        }
        let vibrato = (self.vibrato * std::f32::consts::TAU).sin() * self.mod_wheel * 0.72;
        let speed = (f64::from(self.bend + vibrato) / 12.0).exp2();
        let mut mix = [0.0; 2];
        for slot in self.voices.iter_mut().chain(&mut self.tails) {
            if let Some(voice) = slot {
                if let Some([l, r]) = voice.render(&self.bank, speed, &self.settings) {
                    mix[0] += l;
                    mix[1] += r;
                } else {
                    *slot = None;
                }
            }
        }
        // Spread the two performances before adding stereo time effects.
        let mid = (mix[0] + mix[1]) * 0.5;
        let side = (mix[0] - mix[1]) * 0.5 * self.settings.width;
        let stereo = self
            .amp
            .process([mid + side, mid - side], self.settings.amp);
        self.space
            .process(stereo, self.settings.echo, self.settings.space)
            .map(|value| {
                let gain = value * self.settings.output;
                let excess = (gain.abs() - 0.87).max(0.0);
                gain.signum() * (gain.abs().min(0.87) + excess / (1.0 + excess / 0.125))
            })
    }
}

fn decay(rate: f32, ms: f32) -> f32 {
    (-6.907_755 / (rate * ms * 0.001)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::PARAMS;
    use std::path::PathBuf;

    fn guitar() -> Guitar {
        let path = std::env::var_os("NOCTAVE_GUITAR_TEST_BANK").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/guitar-bank/Electric Guitar.pcm")
            },
            PathBuf::from,
        );
        Guitar::new(
            Bank::shared(&path).expect("prepare the Guitar-TECHS bank first"),
            48_000.0,
        )
    }

    fn mode(guitar: &mut Guitar, mode: usize) {
        guitar.parameter(
            P::Mode as usize,
            PARAMS[P::Mode as usize].normalized(mode as f32),
        );
    }

    #[test]
    fn chug_uses_the_palm_mute_with_a_shorter_envelope() {
        let mut guitar = guitar();
        guitar.load_patch(Patch::from_program(1));
        let mut energy = [0.0_f32; 2];
        for (index, power) in energy.iter_mut().enumerate() {
            guitar.reset();
            mode(&mut guitar, index + 1);
            guitar.note_on(40, 0, 2, 0.9, 0.0);
            for frame in 0..10_000 {
                let [left, _] = guitar.sample();
                if frame >= 2600 {
                    *power += left * left;
                }
            }
        }
        assert!(energy[1] > 0.0 && energy[0] > 4.0 * energy[1], "{energy:?}");
    }

    #[test]
    fn keyswitches_play_the_four_string_harmonics_at_the_expected_ratios() {
        let mut guitar = guitar();
        guitar.load_patch(Patch::from_program(1));
        for (key, partial) in [(16, 6), (17, 4), (18, 3), (19, 2)] {
            guitar.reset();
            guitar.note_on(key, 0, 0, 0.95, 0.0);
            guitar.note_on(40, 0, 1, 0.95, 0.0);
            assert!(guitar.voices[0].is_some());
            let root = 440.0 * 2.0_f64.powf((40.0 - 69.0) / 12.0);
            let f = root * f64::from(partial);
            let mut power = [[0.0_f64; 2]; 3];
            for frame in 0..10_000 {
                let sample = f64::from(guitar.sample()[0]);
                let t = std::f64::consts::TAU * f64::from(frame) / f64::from(RATE);
                for (freq, result) in [f, f - root * 0.36, f + root * 0.36]
                    .into_iter()
                    .zip(&mut power)
                {
                    result[0] += sample * (freq * t).cos();
                    result[1] += sample * (freq * t).sin();
                }
            }
            let [peak, low, high] = power.map(|[i, q]| i.hypot(q));
            assert!(
                peak > 6.0 && peak > low.max(high) * 2.2,
                "fret mode {key} {power:?}"
            );
        }
    }

    #[test]
    fn drop_tuned_chords_and_bend_keep_separate_strings_alive() {
        let mut guitar = guitar();
        guitar.load_patch(Patch::from_program(12));
        for (id, key) in [36, 43, 48].into_iter().enumerate() {
            guitar.note_on(key, 0, id as i32, 0.8, 0.0);
            assert_eq!(guitar.voices[id].unwrap().key.note, key);
        }
        guitar.parameter(P::Bend as usize, 1.0);
        let energy: f32 = (0..1024).map(|_| guitar.sample()[0].powi(2)).sum();
        assert!(energy > 0.1);
        assert!(guitar.bend > 1.9);
        guitar.note_off(43, 0, 1);
        assert!(guitar.voices[1].unwrap().released);
        assert!(!guitar.voices[0].unwrap().released);
    }

    #[test]
    fn overlapping_legato_plays_a_same_string_transition_and_returns_to_the_held_key() {
        let mut guitar = guitar();
        guitar.parameter(P::Legato as usize, 1.0);
        guitar.note_on(40, 0, 1, 0.8, 0.0);
        for _ in 0..3600 {
            guitar.sample();
        }
        let hammer = guitar.bank.legato(0, true, 0, 2).unwrap();
        guitar.note_on(42, 0, 2, 0.8, 0.0);
        let voice = guitar.voices[0].unwrap();
        assert_eq!(voice.first.sample.frames, hammer.frames);
        assert_eq!(voice.anchor.unwrap().id, 1);
        for _ in 0..3600 {
            guitar.sample();
        }
        guitar.note_off(42, 0, 2);
        assert_eq!(guitar.voices[0].unwrap().key.note, 40);
        guitar.note_off(40, 0, 1);
        assert!(!guitar.voices[0].unwrap().held);
    }

    #[test]
    fn guitar_hold_and_pedal_extend_the_sample_before_the_long_release() {
        let mut guitar = guitar();
        guitar.parameter(P::SustainHold as usize, 1.0);
        guitar.parameter(P::Release as usize, 1.0);
        guitar.note_on(40, 0, 1, 0.9, 0.0);
        for _ in 0..4800 {
            guitar.sample();
        }
        guitar.note_off(40, 0, 1);
        let energy = (0..192_000)
            .map(|frame| {
                let sample = guitar.sample()[0];
                if frame > 168_000 {
                    sample * sample
                } else {
                    0.0
                }
            })
            .sum::<f32>();
        assert!(energy > 0.005, "{energy}");
        assert!(!guitar.voices[0].unwrap().released);
        guitar.parameter(P::Pedal as usize, 1.0);
        for _ in 0..100_000 {
            guitar.sample();
        }
        assert!(!guitar.voices[0].unwrap().released);
        guitar.parameter(P::Pedal as usize, 0.0);
        guitar.sample();
        assert!(guitar.voices[0].unwrap().released);
    }

    #[test]
    fn the_high_gain_and_fuzz_amplifiers_are_silent_without_input() {
        for amp in [AmpMode::Overdrive, AmpMode::HighGain, AmpMode::Fuzz] {
            let mut engine = Amp::new(RATE);
            let settings = AmpSettings::new(amp, 1.0, 0.5, RATE);
            for _ in 0..1200 {
                assert_eq!(engine.process([0.0; 2], settings), [0.0; 2]);
            }
        }
    }
}
