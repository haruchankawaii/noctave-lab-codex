//! Short, isolated factory auditions. Never borrow a project's running instrument.
use crate::{
    drums::DrumSynth,
    plugins::{PluginDescriptor, PluginNoteEvent},
    reference_audition::SampleAudition,
    synth::{NativeInstrument, NativeSynth},
};
#[derive(Clone, Debug, serde::Deserialize, PartialEq)]
pub enum Sound {
    Forge { take: usize, patch: Box<noctave_forge::Patch>, files: Box<noctave_forge::Assets> },
    Native(NativeInstrument),
    Program { class_id: String, index: usize },
}
#[derive(serde::Deserialize)]
pub struct Bank {
    pub source: String,
    pub class: String,
    pub param: u32,
    pub names: Vec<String>,
}
pub fn banks() -> &'static [Bank] {
    static B: std::sync::OnceLock<Vec<Bank>> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/programs.json")).expect("valid factory bank")
    })
}
impl Bank {
    pub fn value(&self, index: usize) -> f64 {
        index as f64 / (self.names.len() - 1).max(1) as f64
    }
}
pub fn render(
    sound: Sound,
    descriptor: Option<PluginDescriptor>,
    rate: u32,
) -> Result<SampleAudition, String> {
    if !(8000..=384000).contains(&rate) {
        return Err("Unsupported preview rate".into());
    }
    let mut synth = None;
    let mut kit = None;
    let mut external = None;
    let mut note = 60;
    match sound {
        Sound::Forge { take, patch, files } => {
            let frames = noctave_forge::render_take(take, rate, *patch, &files)?;
            return SampleAudition::single(frames, rate);
        }
        Sound::Native(NativeInstrument::Synth(settings)) => {
            synth = Some(NativeSynth::new(&settings, rate))
        }
        Sound::Native(NativeInstrument::Drums(settings)) => {
            kit = Some(DrumSynth::new(&settings, rate));
            note = 36
        }
        Sound::Program { class_id, index } => {
            let bank = banks()
                .iter()
                .find(|b| b.class == class_id && index < b.names.len())
                .ok_or("Unknown factory preset")?;
            let d = descriptor
                .filter(|d| d.class_id == class_id && d.name == bank.source && d.is_instrument())
                .ok_or("Rescan the Noctave instruments")?;
            if class_id == crate::plugins::orchestra::CLASS {
                note = crate::plugins::orchestra::PREVIEW[index];
            } else if d.name.contains("Bass")
                || d.name.contains("Pulse")
                || d.name.contains("Percussion")
                || d.name.contains("Breaks")
            {
                note = 36
            }
            let mut plugin =
                crate::plugins::isolation::HostedInstrument::isolated(&d, rate as f64, 512)?;
            plugin.prepare_offline_render()?;
            if !plugin
                .parameters()?
                .iter()
                .any(|p| p.id == bank.param && p.step_count + 1 == bank.names.len() as i32)
            {
                return Err("Preset bank version mismatch".into());
            }
            plugin.set_parameter(bank.param, bank.value(index))?;
            external = Some(plugin);
        }
    }
    let n = rate as usize * 3 / 2;
    let (mut left, mut right) = (vec![0.; n], vec![0.; n]);
    let mut events = Vec::with_capacity(8);
    for start in (0..n).step_by(512) {
        let stop = (start + 512).min(n);
        events.clear();
        for (id, pitch) in (if kit.is_some() {
            vec![36, 42, 38, 46]
        } else {
            vec![note]
        })
        .into_iter()
        .enumerate()
        {
            let offset = id * rate as usize / 4;
            for (on, t) in [(true, offset), (false, offset + rate as usize * 9 / 10)] {
                if (start..stop).contains(&t) {
                    events.push((
                        PluginNoteEvent {
                            note: pitch,
                            velocity: if on { 0.78 } else { 0. },
                            on,
                            offset: t - start,
                        },
                        id as i32 + 1,
                    ))
                }
            }
        }
        events.sort_by_key(|e| e.0.offset);
        let (l, r) = (&mut left[start..stop], &mut right[start..stop]);
        if let Some(p) = &mut synth {
            p.process(l, r, &events)
        }
        if let Some(p) = &mut kit {
            p.process(l, r, &events)
        }
        if let Some(p) = &mut external {
            p.process_identified_at_beat(
                l,
                r,
                &events,
                120.,
                start as i64,
                start as f64 * 2. / rate as f64,
                true,
            )?
        }
    }
    let peak = left
        .iter()
        .chain(&right)
        .map(|v| v.abs())
        .fold(0f32, f32::max);
    if peak < 0.00001 {
        return Err(
            "No sound from this key. Open the instrument to audition its mapped range.".into(),
        );
    }
    let gain = (0.35 / peak).min(1.);
    let frames = left
        .into_iter()
        .zip(right)
        .enumerate()
        .map(|(i, (l, r))| {
            let g = gain * ((n - i) as f32 / (rate as f32 * 0.04)).min(1.);
            [l * g, r * g]
        })
        .collect();
    SampleAudition::single(frames, rate)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn factory_catalog_and_native_previews() {
        assert_eq!(banks().len(), 9);
        let orchestra = banks().iter().find(|b| b.class == crate::plugins::orchestra::CLASS).unwrap();
        assert_eq!(orchestra.names.len(), crate::plugins::orchestra::PROGRAMS);
        assert_eq!(orchestra.source, crate::plugins::orchestra::NAME);
        for b in banks() {
            assert!(!b.names.is_empty());
            assert_eq!(b.value(b.names.len() - 1), 1.);
        }
        for p in crate::synth::SynthPreset::ALL {
            render(
                Sound::Native(NativeInstrument::Synth(p.settings())),
                None,
                48000,
            )
            .unwrap();
        }
        for p in crate::drums::DrumPreset::ALL {
            render(
                Sound::Native(NativeInstrument::Drums(Box::new(p.settings()))),
                None,
                48000,
            )
            .unwrap();
        }
    }
}
