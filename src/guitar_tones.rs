//! Reproducible tone recipes; source audio is never replaced by these effects.
use crate::effects::{AudioEffect, EffectKind, EffectSettings, EqFilter, validate_chain};
use std::{fs::File, io::Read, path::Path};

pub const SIGNATURE_FILE: &str = "signature-guitar-tone.json";

fn factory_effect(kind: EffectKind, name: &str) -> AudioEffect {
    let preset = EffectSettings::presets(kind)
        .into_iter()
        .find(|p| p.name == name)
        .expect("guitar recipes reference built-in presets");
    AudioEffect {
        id: uuid::Uuid::new_v4(),
        enabled: true,
        settings: preset.settings,
    }
}

pub fn metalcore_di() -> Vec<AudioEffect> {
    vec![
        factory_effect(EffectKind::GuitarFocus, "Tight Foundation"),
        factory_effect(EffectKind::GuitarAmpCab, "Tight Precision Cab"),
    ]
}

fn validate_signature(chain: &[AudioEffect]) -> Result<(), String> {
    if chain.is_empty() {
        return Err("Add a built-in effect before saving My Tone".into());
    }
    if chain.iter().any(|effect| effect.kind() == EffectKind::Vst3) {
        return Err(
            "My Tone saves built-in effects only. This rack contains a VST3 insert.".into(),
        );
    }
    validate_chain(chain)
}

pub fn save_signature(path: &Path, chain: &[AudioEffect]) -> Result<(), String> {
    validate_signature(chain)?;
    let bytes = serde_json::to_vec_pretty(chain).map_err(|e| e.to_string())?;
    crate::model::atomic_write(path, &bytes, false)
}

pub fn load_signature(path: &Path) -> Result<Vec<AudioEffect>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(metalcore_di()),
        Err(e) => return Err(format!("Could not open My Tone: {e}")),
    };
    // The largest built-in rack (all EQs) fits well below this bound.
    const MAX_BYTES: u64 = 128 * 1024;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read My Tone: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("My Tone file exceeds 128 KiB".into());
    }
    let mut chain: Vec<AudioEffect> =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid My Tone file: {e}"))?;
    validate_signature(&chain)?;
    for effect in &mut chain {
        effect.id = uuid::Uuid::new_v4();
    }
    Ok(chain)
}

pub fn shoegaze_clarity() -> Vec<AudioEffect> {
    let mut cleanup = AudioEffect::new(EffectKind::Eq);
    if let EffectSettings::Eq { bands } = &mut cleanup.settings {
        for band in bands.iter_mut() {
            band.enabled = false;
        }
        bands[0].enabled = true;
        bands[0].filter = EqFilter::HighPass;
        bands[0].frequency_hz = 65.0;
        bands[0].q = 0.707;
        bands[1].enabled = true;
        bands[1].filter = EqFilter::Bell;
        bands[1].frequency_hz = 310.0;
        bands[1].gain_db = -1.5;
        bands[1].q = 0.8;
    }
    vec![
        factory_effect(EffectKind::GuitarFocus, "Shoegaze Separation"),
        factory_effect(EffectKind::Distortion, "Glass Wall"),
        cleanup,
    ]
}
