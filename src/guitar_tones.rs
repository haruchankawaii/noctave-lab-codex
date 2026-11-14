//! Reproducible tone recipes; source audio is never replaced by these effects.
use crate::effects::{AudioEffect, EffectKind, EffectSettings, EqFilter};

pub fn shoegaze_clarity() -> Vec<AudioEffect> {
    let focus = EffectSettings::presets(EffectKind::GuitarFocus)
        .into_iter()
        .find(|p| p.name == "Shoegaze Separation")
        .unwrap()
        .settings;
    let drive = EffectSettings::presets(EffectKind::Distortion)
        .into_iter()
        .find(|p| p.name == "Glass Wall")
        .unwrap()
        .settings;
    let mut cleanup = EffectSettings::new(EffectKind::Eq);
    if let EffectSettings::Eq { bands } = &mut cleanup {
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
    [focus, drive, cleanup]
        .into_iter()
        .map(|settings| {
            let mut effect = AudioEffect::new(settings.kind());
            effect.settings = settings;
            effect
        })
        .collect()
}
