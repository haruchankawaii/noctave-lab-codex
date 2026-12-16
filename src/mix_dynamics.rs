//! Linked, feed-forward dynamics. Coefficients and metering connections
//! are prepared on the control thread. Sidechain audio is detector-only.
use crate::effects::EffectSettings;
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicU32, Ordering},
};
use uuid::Uuid;
type Meter = Arc<AtomicU32>;
static METERS: OnceLock<Mutex<std::collections::HashMap<Uuid, Weak<AtomicU32>>>> = OnceLock::new();
pub fn meter(id: Uuid) -> Meter {
    let mut m = METERS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(v) = m.get(&id).and_then(Weak::upgrade) {
        return v;
    }
    m.retain(|_, v| v.strong_count() > 0);
    let v = Meter::default();
    m.insert(id, Arc::downgrade(&v));
    v
}
#[derive(Clone, Copy, Default)]
struct Band {
    z: [f64; 2],
}
impl Band {
    fn tick(&mut self, x: f32, k: [f64; 3]) -> f32 {
        // Trapezoidal state-variable filter with unity band-pass gain at centre.
        let [g, r, a] = k;
        let b = (self.z[0] + g * (x as f64 - self.z[1])) * a;
        let l = self.z[1] + g * b;
        self.z = [2. * b - self.z[0], 2. * l - self.z[1]];
        (r * b) as f32
    }
}
#[derive(Default)]
pub(crate) struct Dynamics {
    pub meter: Meter,
    band: bool,
    listen: bool,
    rms: bool,
    mix: f32,
    hp: f32,
    filter: [f64; 3],
    key: [Band; 2],
    program: [Band; 2],
    low: [f32; 2],
    power: f32,
    rms_rate: f32,
    threshold: f32,
    slope: f32,
    range: f32,
    makeup: f32,
    attack: f32,
    release: f32,
    gain_db: f32,
}
fn finite(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-64., 64.)
    } else {
        0.
    }
}
impl Dynamics {
    pub fn reset(&mut self) {
        self.key = Default::default();
        self.program = Default::default();
        self.gain_db = 0.;
        self.power = 0.;
        self.low = [0.; 2];
        self.meter.store(0, Ordering::Relaxed);
    }
    pub fn update(&mut self, s: &EffectSettings, rate: u32) {
        let sr = rate.max(1) as f32;
        let coef = |ms: f32| 1. - (-1000. / (ms * sr)).exp();
        let (t, a, r) = match *s {
            EffectSettings::DynamicEq {
                frequency_hz,
                q,
                threshold_db,
                range_db,
                attack_ms,
                release_ms,
                listen,
            } => {
                self.band = true;
                self.listen = listen;
                self.range = range_db;
                self.mix = 1.;
                self.rms = true;
                let g = (std::f64::consts::PI
                    * (frequency_hz as f64 / sr as f64).clamp(0.00001, 0.475))
                .tan();
                let k = 1. / (q as f64).clamp(0.25, 16.);
                self.filter = [g, k, 1. / (1. + g * (k + g))];
                (threshold_db, attack_ms, release_ms)
            }
            EffectSettings::BusCompressor {
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
                detector_hp,
                makeup_db,
                mix,
                rms,
            } => {
                self.band = false;
                self.mix = mix;
                self.makeup = makeup_db;
                self.rms = rms;
                self.slope = 1. / ratio.max(1.) - 1.;
                self.hp = 1. - (-std::f32::consts::TAU * detector_hp.max(0.) / sr).exp();
                (threshold_db, attack_ms, release_ms)
            }
            _ => return,
        };
        self.threshold = t;
        self.attack = coef(a.max(0.1));
        self.release = coef(r.max(5.));
        self.rms_rate = coef(if self.band { 2. } else { 10. });
    }
    pub fn process(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        let mut peak = 0f32;
        for (i, frame) in frames.iter_mut().enumerate() {
            let x = frame.map(finite);
            let detect = key.map_or(x, |k| k.get(i).copied().unwrap_or_default().map(finite));
            let y = [0, 1].map(|c| {
                if self.band {
                    self.key[c].tick(detect[c], self.filter)
                } else if self.hp > 0. {
                    self.low[c] += self.hp * (detect[c] - self.low[c]);
                    detect[c] - self.low[c]
                } else {
                    detect[c]
                }
            });
            let power = if self.rms {
                self.power += self.rms_rate * (0.5 * (y[0] * y[0] + y[1] * y[1]) - self.power);
                self.power
            } else {
                y[0].abs().max(y[1].abs()).powi(2)
            };
            let over = 10. * power.max(1e-16).log10() - self.threshold;
            let knee = if over < -3. {
                0.
            } else if over > 3. {
                over
            } else {
                (over + 3.).powi(2) / 12.
            };
            let target = if self.band {
                self.range * (knee / 12.).min(1.)
            } else {
                self.slope * knee
            };
            let speed = if target.abs() > self.gain_db.abs() {
                self.attack
            } else {
                self.release
            };
            self.gain_db += speed * (target - self.gain_db);
            peak = peak.max(self.gain_db.abs());
            let gain = 10f32.powf((self.gain_db + self.makeup) / 20.);
            *frame = [0, 1].map(|c| {
                let signal = if self.band {
                    self.program[c].tick(x[c], self.filter)
                } else {
                    x[c]
                };
                finite(if self.listen {
                    signal
                } else {
                    x[c] + self.mix * (gain - 1.) * signal
                })
            });
        }
        self.meter.store(peak.to_bits(), Ordering::Relaxed);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectKind;
    fn tone(hz: f32) -> Vec<[f32; 2]> {
        (0..24000)
            .map(|i| [0.5 * (std::f32::consts::TAU * hz * i as f32 / 48000.).sin(); 2])
            .collect()
    }
    fn energy(x: &[[f32; 2]]) -> f32 {
        x[12000..].iter().map(|a| a[0] * a[0]).sum()
    }
    #[test]
    fn bell_tracks_only_the_selected_region() {
        let mut d = Dynamics::default();
        d.update(&EffectSettings::new(EffectKind::DynamicEq), 48000);
        for (hz, lo, hi) in [(3200., 0.37, 0.45), (160., 0.98, 1.01)] {
            let mut x = tone(hz);
            let before = energy(&x);
            d.reset();
            d.process(&mut x, None);
            assert!((lo..hi).contains(&(energy(&x) / before)));
        }
    }
    #[test]
    fn keyed_parallel_compression_respects_dry_and_silence() {
        let mut d = Dynamics::default();
        let mut s = EffectSettings::new(EffectKind::BusCompressor);
        d.update(&s, 48000);
        let dry = tone(110.);
        let mut x = dry.clone();
        d.process(&mut x, Some(&[]));
        assert_eq!(x, dry);
        d.process(&mut x, Some(&tone(900.)));
        assert!(energy(&x) < energy(&dry) * 0.55);
        if let EffectSettings::BusCompressor { mix, .. } = &mut s {
            *mix = 0.
        }
        d.update(&s, 48000);
        x.clone_from(&dry);
        d.process(&mut x, None);
        assert_eq!(x, dry);
    }
}
