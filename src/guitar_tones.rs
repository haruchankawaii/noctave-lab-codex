//! Reproducible tone recipes; source audio is never replaced by these effects.
use crate::effects::{AudioEffect, EffectKind, EffectSettings, EqFilter, validate_chain};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path};
use uuid::Uuid;

pub const SIGNATURE_FILE: &str = "signature-guitar-tone.json";
const MAX_TONES: usize = 24;
const MAX_TONE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TONE_NAME: usize = 48;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GuitarTone {
    pub id: Uuid,
    pub name: String,
    effects: Vec<AudioEffect>,
}

impl GuitarTone {
    pub fn rack(&self) -> Vec<AudioEffect> {
        let mut effects = self.effects.clone();
        for effect in &mut effects {
            effect.id = Uuid::new_v4();
        }
        effects
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ToneLibrary {
    pub favorite: Option<Uuid>,
    pub tones: Vec<GuitarTone>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SavedTones {
    Library(ToneLibrary),
    Legacy(Vec<AudioEffect>),
}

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
        return Err("Add an effect before saving My Tone".into());
    }
    validate_chain(chain)
}

/// The library is shared across sessions. Resolve relative plug-in paths here
/// so a rack can be recalled from a project in a different folder.
pub fn resolve_plugins(chain: &mut [AudioEffect], directory: &Path) -> Result<(), String> {
    for effect in chain {
        let EffectSettings::Vst3 { plugin } = &mut effect.settings else { continue };
        let path = directory.join(&plugin.path);
        if !path.exists() {
            return Err(format!("VST3 '{}' is unavailable at {}", plugin.name, path.display()));
        }
        plugin.path = path.to_str().ok_or("VST3 path cannot be saved as text")?.to_owned();
    }
    Ok(())
}

pub fn save_signature(path: &Path, chain: &[AudioEffect]) -> Result<(), String> {
    let mut library = ToneLibrary::load(path)?;
    let tone = library.favorite.or_else(|| {
        library
            .tones
            .iter()
            .find(|tone| tone.name.eq_ignore_ascii_case("My Tone"))
            .map(|tone| tone.id)
    });
    if let Some(tone) = tone {
        library.update(tone, chain)?;
        library.favorite = Some(tone);
    } else {
        library.favorite = Some(library.add("My Tone", chain)?);
    }
    library.save(path)
}

pub fn load_signature(path: &Path) -> Result<Vec<AudioEffect>, String> {
    let library = ToneLibrary::load(path)?;
    Ok(library
        .favorite
        .and_then(|id| library.get(id))
        .map_or_else(metalcore_di, GuitarTone::rack))
}

impl ToneLibrary {
    pub fn get(&self, id: Uuid) -> Option<&GuitarTone> {
        self.tones.iter().find(|tone| tone.id == id)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("Could not open My Tone: {error}")),
        };
        let mut bytes = Vec::new();
        file.take(MAX_TONE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Could not read My Tone: {error}"))?;
        if bytes.len() as u64 > MAX_TONE_BYTES {
            return Err("My Tone library exceeds 32 MiB".into());
        }
        let file: SavedTones = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid My Tone file: {error}"))?;
        let library = match file {
            SavedTones::Library(library) => library,
            SavedTones::Legacy(effects) => Self {
                favorite: Some(Uuid::nil()),
                tones: vec![GuitarTone {
                    id: Uuid::nil(),
                    name: "My Tone".into(),
                    effects,
                }],
            },
        };
        library.validate()?;
        Ok(library)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_TONE_BYTES {
            return Err("My Tone library exceeds 32 MiB".into());
        }
        crate::model::atomic_write(path, &bytes, false)
    }

    pub fn add(&mut self, name: &str, effects: &[AudioEffect]) -> Result<Uuid, String> {
        validate_signature(effects)?;
        let name = name.trim();
        if !valid_name(name) {
            return Err("Enter a tone name between 1 and 48 characters".into());
        }
        if self
            .tones
            .iter()
            .any(|tone| tone.name.to_lowercase() == name.to_lowercase())
        {
            return Err(format!(
                "'{name}' already exists. Use Update on that tone to replace its rack."
            ));
        }
        if self.tones.len() >= MAX_TONES {
            return Err("The tone library is full (24 racks)".into());
        }
        let id = Uuid::new_v4();
        self.tones.push(GuitarTone {
            id,
            name: name.to_string(),
            effects: effects.to_vec(),
        });
        Ok(id)
    }

    pub fn update(&mut self, id: Uuid, effects: &[AudioEffect]) -> Result<(), String> {
        validate_signature(effects)?;
        let tone = self
            .tones
            .iter_mut()
            .find(|tone| tone.id == id)
            .ok_or("The saved tone is unavailable")?;
        tone.effects = effects.to_vec();
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.tones.len() > MAX_TONES || self.favorite.is_some_and(|id| self.get(id).is_none()) {
            return Err("Invalid My Tone library".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for tone in &self.tones {
            if !valid_name(&tone.name)
                || !ids.insert(tone.id)
                || !names.insert(tone.name.to_lowercase())
            {
                return Err("Invalid or duplicate saved tone".into());
            }
            validate_signature(&tone.effects)?;
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && name.chars().count() <= MAX_TONE_NAME
        && !name.chars().any(char::is_control)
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
