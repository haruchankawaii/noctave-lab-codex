use std::{io, sync::Arc};

use crate::{
    bank::{Bank, MAX_KEY, MIN_KEY, RATE, Sample},
    patch::{BEND_CENTER, P, Patch},
    stream::Stream,
};

const VOICES: usize = 88;
const RELEASES: usize = 28;
const DAMPERLESS: u8 = 89;

#[derive(Clone, Copy)]
struct Tap {
    sample: Sample,
    phase: f64,
    step: f64,
    previous: [f32; 2],
}

impl Tap {
    fn new(sample: Sample, pitch: u8, rate: f32, detune: f64) -> Self {
        let semitones = f64::from(pitch) - f64::from(sample.root) + detune;
        Self {
            sample,
            phase: 0.0,
            step: f64::from(RATE / rate) * (semitones / 12.0).exp2(),
            previous: [0.0; 2],
        }
    }

    fn next(
        &mut self,
        stream: &Stream,
        slot: usize,
        speed: f32,
        offline: bool,
    ) -> Option<[f32; 2]> {
        if (self.phase as usize).saturating_add(1) >= self.sample.frames {
            return None;
        }
        self.previous = stream
            .sample(slot, self.sample, self.phase, offline)
            .map(|stereo| stereo.map(|channel| channel * self.sample.calibration))
            .unwrap_or_else(|| self.previous.map(|channel| channel * 0.96));
        self.phase += self.step * f64::from(speed);
        Some(self.previous)
    }
}

#[derive(Clone, Copy)]
struct Voice {
    key: u8,
    channel: i16,
    id: i32,
    held: bool,
    restruck: bool,
    hold_left: u32,
    age: u32,
    velocity: u8,
    gain: f32,
    damper: f32,
    decay: f32,
    fade_ms: f32,
    main: Tap,
    halo: Option<Tap>,
}

#[derive(Clone, Copy)]
struct Tail {
    sample: Tap,
    gain: f32,
    follows_bend: bool,
}

struct DelayLine {
    buffer: Vec<f32>,
    cursor: usize,
    dark: f32,
}

struct Room([DelayLine; 4]);

impl Room {
    fn new(rate: f32) -> Self {
        Self([0.0289, 0.0347, 0.0433, 0.0511].map(|seconds| DelayLine {
            buffer: vec![0.0; (rate * seconds) as usize],
            cursor: 0,
            dark: 0.0,
        }))
    }

    fn clear(&mut self) {
        for line in &mut self.0 {
            line.buffer.fill(0.0);
            line.cursor = 0;
            line.dark = 0.0;
        }
    }

    fn process(&mut self, [l, r]: [f32; 2], size: f32) -> [f32; 2] {
        let a = self.0.each_mut().map(|line| {
            line.dark += 0.26 * (line.buffer[line.cursor] - line.dark);
            line.dark
        });
        let [a, b, c, d] = a;
        let feedback = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        let drive = [l, r, l, -r];
        let damping = 0.30 + size * 0.168;
        for (idx, line) in self.0.iter_mut().enumerate() {
            line.buffer[line.cursor] = drive[idx] * 0.22 + feedback[idx] * damping;
            line.cursor = (line.cursor + 1) % line.buffer.len();
        }
        [a + c - d * 0.68, b + d - a * 0.68]
    }
}

#[derive(Clone, Copy)]
struct Settings {
    output: f32,
    tone: f32,
    touch: f32,
    width: f32,
    release_ms: f32,
    sustain_ms: f32,
    hammer: f32,
    resonance: f32,
    pedal_noise: f32,
    hall: f32,
    size: f32,
    air: f32,
    attack_ms: f32,
    bend_range: f32,
}

impl Settings {
    fn new(patch: Patch) -> Self {
        Self {
            output: 10.0_f32.powf(patch.plain(P::Output) / 20.0),
            tone: patch.plain(P::Tone) / 100.0,
            touch: patch.plain(P::Touch) / 100.0,
            width: patch.plain(P::Width) / 100.0,
            release_ms: patch.plain(P::Release),
            sustain_ms: patch.plain(P::SustainHold),
            hammer: patch.unit(P::Hammer),
            resonance: patch.unit(P::Resonance),
            pedal_noise: patch.unit(P::PedalNoise),
            hall: patch.plain(P::Hall) / 100.0,
            size: patch.unit(P::Size),
            air: patch.unit(P::Air),
            attack_ms: patch.plain(P::Attack),
            bend_range: patch.plain(P::BendRange),
        }
    }
}

pub struct Piano {
    pub patch: Patch,
    bank: Arc<Bank>,
    stream: Stream,
    pub offline: bool,
    rate: f32,
    settings: Settings,
    notes: [Option<Voice>; VOICES],
    releases: [Option<Tail>; RELEASES],
    stolen: [f32; 2],
    pedal_alt: bool,
    target_speed: f32,
    speed: f32,
    wheel: f32,
    body: [f32; 2],
    room: Room,
    smoothing: f32,
    tone_pole: f32,
}

impl Piano {
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        let patch = Patch::from_program(0);
        Self {
            patch,
            stream: Stream::new(Arc::clone(&bank), VOICES * 2 + RELEASES),
            bank,
            offline: true,
            rate,
            settings: Settings::new(patch),
            notes: [None; VOICES],
            releases: [None; RELEASES],
            stolen: [0.0; 2],
            pedal_alt: false,
            target_speed: 1.0,
            speed: 1.0,
            wheel: 0.0,
            body: [0.0; 2],
            smoothing: 1.0 - (-1.0 / (0.0025 * rate)).exp(),
            tone_pole: 1.0 - (-std::f32::consts::TAU * 1_650.0 / rate).exp(),
            room: Room::new(rate),
        }
    }

    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        self.stream.start()?;
        self.rate = rate;
        self.smoothing = 1.0 - (-1.0 / (0.0025 * rate)).exp();
        self.tone_pole = 1.0 - (-std::f32::consts::TAU * 1_650.0 / rate).exp();
        self.room = Room::new(rate);
        self.reset();
        Ok(())
    }

    pub fn reset(&mut self) {
        self.notes.fill(None);
        self.releases.fill(None);
        self.stolen = [0.0; 2];
        self.body = [0.0; 2];
        self.room.clear();
        self.pedal_alt = false;
        self.patch.apply(P::MidiPedal as usize, 0.0);
        self.speed = self.target_speed;
        self.wheel = self.patch.unit(P::Wheel);
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.settings = Settings::new(patch);
        self.update_bend();
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        let previous = self.patch;
        if !self.patch.apply(id, value) || self.patch == previous {
            return;
        }
        if id < P::Bend as usize || id == P::SustainHold as usize {
            self.settings = Settings::new(self.patch);
        }
        if id == P::Bend as usize || id == P::BendRange as usize || id == P::Program as usize {
            self.update_bend();
        }
        if id == P::Pedal as usize || id == P::MidiPedal as usize {
            let before = previous.pedal();
            let after = self.patch.pedal();
            if before != after {
                self.move_pedal(before, after);
            }
        }
    }

    fn update_bend(&mut self) {
        let displacement = self.patch.unit(P::Bend) - BEND_CENTER;
        let span = if displacement >= 0.0 {
            1.0 - BEND_CENTER
        } else {
            BEND_CENTER
        };
        self.target_speed = ((displacement / span) * self.settings.bend_range / 12.0).exp2();
    }

    fn velocity(&self, velocity: f32) -> f32 {
        let touch = (-self.settings.touch).exp2();
        let soft = 1.0 - self.patch.unit(P::Soft) * 0.22;
        (velocity.powf(touch) * soft).clamp(1.0 / 127.0, 1.0)
    }

    pub fn note_on(&mut self, key: i16, channel: i16, id: i32, velocity: f32, tuning: f32) {
        if !(i16::from(MIN_KEY)..=i16::from(MAX_KEY)).contains(&key)
            || !velocity.is_finite()
            || !tuning.is_finite()
        {
            return;
        }
        if velocity <= 0.0 {
            self.note_off(key, channel, id);
            return;
        }
        let key = key as u8;
        let touch = self.velocity(velocity.min(1.0));
        let velocity = (touch * 127.0).round() as u8;
        let tuning = f64::from(tuning.clamp(-100.0, 100.0)) * 0.01;
        let rate = self.rate;
        for voice in self
            .notes
            .iter_mut()
            .flatten()
            .filter(|voice| voice.key == key && voice.channel == channel)
        {
            voice.held = false;
            voice.restruck = true;
            voice.hold_left = 0;
            voice.decay = voice.decay.min(release_multiplier(rate, 55.0));
        }
        let index = self
            .notes
            .iter()
            .position(Option::is_none)
            .unwrap_or_else(|| {
                self.notes
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        voice_priority(a.unwrap()).total_cmp(&voice_priority(b.unwrap()))
                    })
                    .map_or(0, |(i, _)| i)
            });
        if let Some(replaced) = self.notes[index] {
            for (hold, source) in self.stolen.iter_mut().zip(replaced.main.previous) {
                *hold += source * replaced.gain * replaced.damper;
            }
        }
        let instrument_gain = 0.024 + 0.976 * touch.powf(1.36);
        let main = Tap::new(self.bank.attack(key, velocity), key, rate, tuning);
        let halo_key = key + 12;
        let halo = (halo_key <= MAX_KEY && self.settings.air > 0.0).then(|| {
            Tap::new(
                self.bank
                    .attack(halo_key, velocity.saturating_sub(16).max(1)),
                halo_key,
                rate,
                0.034,
            )
        });
        self.notes[index] = Some(Voice {
            key,
            channel,
            id,
            held: true,
            restruck: false,
            hold_left: 0,
            age: 0,
            velocity,
            gain: instrument_gain,
            damper: 1.0,
            decay: 1.0,
            fade_ms: self.settings.attack_ms.max(0.28 + (1.0 - touch) * 0.46),
            main,
            halo,
        });
    }

    pub fn note_off(&mut self, key: i16, channel: i16, id: i32) {
        let Some(index) = self.notes.iter().position(|voice| {
            voice.is_some_and(|voice| {
                voice.held
                    && voice.channel == channel
                    && if id >= 0 {
                        voice.id == id
                    } else {
                        i16::from(voice.key) == key
                    }
            })
        }) else {
            return;
        };
        let mut voice = self.notes[index].unwrap();
        voice.held = false;
        voice.hold_left = (self.settings.sustain_ms * self.rate * 0.001).round() as u32;
        self.push_tail(
            self.bank.hammer(voice.key),
            voice.key,
            self.settings.hammer * (0.036 + 0.075 * f32::from(voice.velocity) / 127.0),
            true,
        );
        let pedal = self.patch.pedal();
        if pedal < 0.5 && voice.hold_left == 0 {
            self.damp(&mut voice, pedal);
        }
        self.notes[index] = Some(voice);
    }

    fn damp(&mut self, voice: &mut Voice, pedal: f32) {
        if voice.key >= DAMPERLESS {
            return;
        }
        let low = f32::from(MAX_KEY - voice.key) / f32::from(MAX_KEY - MIN_KEY);
        let release = self.settings.release_ms * (0.55 + low * 0.9 + 2.5 * pedal);
        let was_open = voice.decay == 1.0;
        voice.decay = release_multiplier(self.rate, release);
        if was_open {
            let held = voice.age as f32 / self.rate;
            let layer = if held < 0.13 {
                0
            } else if voice.velocity < 45 {
                1
            } else {
                2
            };
            if let Some(resonance) = self.bank.resonance(voice.key, layer) {
                let gain = self.settings.resonance
                    * 0.27
                    * voice.gain
                    * (1.0 - (held / 5.8).clamp(0.0, 0.89));
                self.push_tail(resonance, voice.key, gain, true);
            }
        }
    }

    fn move_pedal(&mut self, previous: f32, current: f32) {
        let down = current >= 0.5;
        let was_down = previous >= 0.5;
        if down != was_down {
            let pedal = self.bank.pedal(down, self.pedal_alt);
            self.pedal_alt = !self.pedal_alt;
            self.push_tail(pedal, pedal.root, self.settings.pedal_noise * 0.11, false);
        }
        for index in 0..self.notes.len() {
            if let Some(mut voice) = self.notes[index]
                .filter(|voice| !voice.held && !voice.restruck && voice.hold_left == 0)
            {
                if down && voice.damper > 0.05 {
                    voice.decay = 1.0;
                } else if !down {
                    self.damp(&mut voice, current);
                }
                self.notes[index] = Some(voice);
            }
        }
    }

    fn push_tail(&mut self, sample: Sample, key: u8, gain: f32, follows_bend: bool) {
        if gain <= 0.0001 {
            return;
        }
        let vacant = self.releases.iter().position(Option::is_none);
        let slot = vacant.unwrap_or_else(|| {
            self.releases
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    a.unwrap().sample.phase.total_cmp(&b.unwrap().sample.phase)
                })
                .map_or(0, |(index, _)| index)
        });
        self.releases[slot] = Some(Tail {
            sample: Tap::new(sample, key, self.rate, 0.0),
            gain,
            follows_bend,
        });
    }

    pub fn sample(&mut self) -> [f32; 2] {
        self.speed += (self.target_speed - self.speed) * self.smoothing;
        self.wheel += (self.patch.unit(P::Wheel) - self.wheel) * self.smoothing;
        let controls = self.settings;
        let air = controls.air * (0.75 + self.wheel * 0.48);
        let pedal = self.patch.pedal();
        let mut expired_holds = 0_u128;
        let mut stereo = self.stolen;
        for sample in &mut self.stolen {
            *sample *= 0.985;
        }
        for (index, slot) in self.notes.iter_mut().enumerate() {
            let Some(voice) = slot.as_mut() else { continue };
            let Some(source) = voice
                .main
                .next(&self.stream, index * 2, self.speed, self.offline)
            else {
                *slot = None;
                continue;
            };
            voice.age = voice.age.saturating_add(1);
            if voice.hold_left > 0 {
                voice.hold_left -= 1;
                if voice.hold_left == 0 && pedal < 0.5 {
                    expired_holds |= 1 << index;
                }
            }
            let ms = voice.age as f32 * (1_000.0 / self.rate);
            let fade = (ms / voice.fade_ms.max(0.16)).min(1.0);
            let gain = voice.gain * voice.damper * fade;
            for (channel, sample) in stereo.iter_mut().zip(source) {
                *channel += sample * gain;
            }
            if let Some(halo) = voice.halo.as_mut()
                && let Some(source) =
                    halo.next(&self.stream, index * 2 + 1, self.speed, self.offline)
            {
                let rise = (ms / 125.0).min(1.0);
                stereo[0] += source[1] * gain * air * rise * 0.48;
                stereo[1] += source[0] * gain * air * rise * 0.48;
            }
            voice.damper *= voice.decay;
            if voice.damper < 0.00003 {
                *slot = None;
            }
        }
        while expired_holds != 0 {
            let index = expired_holds.trailing_zeros() as usize;
            expired_holds &= expired_holds - 1;
            if let Some(mut voice) = self.notes[index] {
                self.damp(&mut voice, pedal);
                self.notes[index] = Some(voice);
            }
        }
        for (index, slot) in self.releases.iter_mut().enumerate() {
            let Some(tail) = slot.as_mut() else { continue };
            let speed = if tail.follows_bend { self.speed } else { 1.0 };
            if let Some(sample) =
                tail.sample
                    .next(&self.stream, VOICES * 2 + index, speed, self.offline)
            {
                for (output, input) in stereo.iter_mut().zip(sample) {
                    *output += input * tail.gain;
                }
            } else {
                *slot = None;
            }
        }
        let tone =
            (controls.tone + 0.17 * self.wheel - 0.10 * self.patch.unit(P::Soft)).clamp(-1.0, 1.0);
        for (ch, low) in stereo.iter_mut().zip(&mut self.body) {
            *low += self.tone_pole * (*ch - *low);
            let high = *ch - *low;
            *ch += high * if tone < 0.0 { tone * 0.94 } else { tone * 0.56 };
        }
        let wet = self.room.process(stereo, controls.size);
        let room_gain = (controls.hall + self.wheel * 0.07).min(0.9);
        let [l, r] = std::array::from_fn(|ch| stereo[ch] + wet[ch] * room_gain);
        let mid = (l + r) * 0.5;
        let side = (l - r) * 0.5 * controls.width;
        [mid + side, mid - side].map(|sample| protect_peak(sample * controls.output))
    }
}

fn voice_priority(voice: Voice) -> f32 {
    voice.gain * voice.damper / (1.0 + voice.age as f32 / 80_000.0)
        + if voice.held { 0.6 } else { 0.0 }
}

fn release_multiplier(rate: f32, millis: f32) -> f32 {
    (-6.907_755 / (rate * (millis / 1_000.0)).max(1.0)).exp()
}

#[inline]
fn protect_peak(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude <= 0.82 {
        value
    } else {
        (0.82 + 0.18 * (1.0 - (-(magnitude - 0.82) / 0.18).exp())).copysign(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::PRESETS;
    use std::{collections::HashSet, path::PathBuf};

    fn recorded_bank() -> Arc<Bank> {
        let path = std::env::var_os("NOCTAVE_PIANO_TEST_BANK")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/piano-bank/Concert Grand.pcm")
            });
        Bank::shared(&path).expect("prepare the Salamander bank with scripts/prepare-piano-bank.py")
    }

    fn measure_voice(piano: &mut Piano, samples: usize) -> (f32, usize) {
        let mut power = 0.0;
        let mut crossings = 0;
        let mut previous = 0.0;
        for _ in 0..samples {
            let [left, right] = piano.sample();
            assert!(left.is_finite() && right.is_finite());
            let mid = (left + right) * 0.5;
            power += mid * mid;
            crossings += usize::from(previous <= 0.0 && mid > 0.0);
            previous = mid;
        }
        ((power / samples as f32).sqrt(), crossings)
    }

    #[test]
    fn real_piano_has_recorded_touch_and_pitch_bend_moves_an_active_voice() {
        let bank = recorded_bank();
        assert!(Arc::ptr_eq(&bank, &recorded_bank()));
        let mut piano = Piano::new(bank, 48_000.0);
        piano.note_on(69, 0, 1, 0.16, 0.0);
        let (quiet, _) = measure_voice(&mut piano, 12_000);
        piano.reset();
        piano.note_on(69, 0, 2, 0.90, 0.0);
        let (strong, _) = measure_voice(&mut piano, 12_000);
        assert!(strong > quiet * 2.0, "{strong} / {quiet}");
        piano.parameter(P::Bend as usize, 1.0);
        measure_voice(&mut piano, 3600);
        assert!((piano.speed - 2.0f32.powf(2.0 / 12.0)).abs() < 0.0002);
        assert_eq!(piano.notes.iter().flatten().count(), 1);
        let voice = piano.notes.iter().flatten().next().unwrap();
        assert_eq!(voice.id, 2);
        assert!(voice.main.phase > 12_000.0 + 3600.0);
        piano.parameter(P::Wheel as usize, 0.9);
        measure_voice(&mut piano, 2400);
        assert!((piano.wheel - 0.9).abs() < 0.0002);
    }

    #[test]
    fn damper_releases_after_pedal_up_with_mechanical_sounds_muted_by_default() {
        let mut piano = Piano::new(recorded_bank(), 48_000.0);
        let cc64 = crate::profile::controller_parameter(64).unwrap() as usize;
        for index in 0..PRESETS.len() {
            let patch = Patch::from_program(index);
            assert_eq!(patch.unit(P::Hammer), 0.0);
            assert_eq!(patch.unit(P::PedalNoise), 0.0);
        }
        piano.parameter(cc64, 1.0);
        piano.note_on(48, 0, 1, 0.76, 0.0);
        measure_voice(&mut piano, 2400);
        piano.note_off(48, 0, 1);
        assert!(piano.releases.iter().all(Option::is_none));
        measure_voice(&mut piano, 16_000);
        assert_eq!(piano.notes.iter().flatten().next().unwrap().decay, 1.0);
        piano.parameter(cc64, 0.0);
        measure_voice(&mut piano, 15_000);
        assert!(piano.notes.iter().all(Option::is_none));
    }

    #[test]
    fn releasing_the_midi_pedal_preserves_manual_sustain_and_its_audio_tail() {
        let mut piano = Piano::new(recorded_bank(), 48_000.0);
        let cc64 = crate::profile::controller_parameter(64).unwrap() as usize;
        piano.parameter(P::Pedal as usize, 0.75);
        piano.parameter(cc64, 1.0);
        piano.note_on(48, 0, 1, 0.76, 0.0);
        measure_voice(&mut piano, 2400);
        piano.note_off(48, 0, 1);
        piano.parameter(cc64, 0.0);
        let (held, _) = measure_voice(&mut piano, 12_000);
        assert_eq!(piano.patch.unit(P::Pedal), 0.75);
        assert!(held > 0.003);
        assert_eq!(piano.notes.iter().flatten().next().unwrap().decay, 1.0);

        piano.parameter(P::Pedal as usize, 0.0);
        measure_voice(&mut piano, 24_000);
        assert!(piano.notes.iter().all(Option::is_none));
    }

    #[test]
    fn sustain_hold_delays_damping_and_a_restrike_replaces_the_held_string() {
        let mut piano = Piano::new(recorded_bank(), 48_000.0);
        piano.parameter(P::SustainHold as usize, 0.25);
        piano.parameter(P::Release as usize, 1.0);
        piano.note_on(48, 0, 1, 0.70, 0.0);
        measure_voice(&mut piano, 4800);
        piano.note_off(48, 0, 1);
        let (sustained, _) = measure_voice(&mut piano, 43_200);
        let voice = piano.notes.iter().flatten().next().unwrap();
        assert!(sustained > 0.003 && (voice.hold_left, voice.decay) == (4800, 1.0));
        measure_voice(&mut piano, 5000);
        assert!(piano.notes.iter().flatten().next().unwrap().decay < 1.0);
        piano.note_on(48, 0, 2, 0.85, 0.0);
        measure_voice(&mut piano, 5600);
        assert_eq!(
            piano
                .notes
                .iter()
                .flatten()
                .map(|v| v.id)
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn increasing_midi_velocity_keeps_the_piano_attack_progressively_louder() {
        let mut piano = Piano::new(recorded_bank(), 48_000.0);
        for note in [36, 60, 76] {
            let mut previous = 0.0;
            for velocity in [16_u8, 32, 48, 64, 80, 96, 112, 127] {
                piano.reset();
                piano.note_on(note, 0, 1, f32::from(velocity) / 127.0, 0.0);
                let (level, _) = measure_voice(&mut piano, 5760);
                assert!(
                    level > previous,
                    "note {note}, velocity {velocity}, {level} <= {previous}"
                );
                previous = level;
            }
        }
    }

    #[test]
    fn every_factory_program_renders_its_own_stereo_voicing() {
        let mut piano = Piano::new(recorded_bank(), 48_000.0);
        let mut signatures = HashSet::new();
        for (index, preset) in PRESETS.iter().enumerate() {
            piano.load_patch(Patch::from_program(index));
            piano.reset();
            for (id, key) in [45, 61, 69, 88].into_iter().enumerate() {
                piano.note_on(key, 0, id as i32, 0.76, 0.0);
            }
            let mut peak = 0.0_f32;
            let mut shape = [0.0_f32; 8];
            for tick in 0..12_000 {
                if tick == 9000 {
                    for (id, key) in [45, 61, 69, 88].into_iter().enumerate() {
                        piano.note_off(key, 0, id as i32);
                    }
                }
                let [l, r] = piano.sample();
                assert!(l.is_finite() && r.is_finite(), "{}", preset.name);
                peak = peak.max(l.abs()).max(r.abs());
                let window = tick / 3000 * 2;
                shape[window] += l * l + r * r;
                shape[window + 1] += (l - r).powi(2);
            }
            assert!((0.005..1.0).contains(&peak), "{}: {peak}", preset.name);
            let signature = shape.map(|value| (value * 10_000.0).round() as u32);
            assert!(signatures.insert(signature), "{}", preset.name);
        }
        assert_eq!(signatures.len(), 32);
    }
}
