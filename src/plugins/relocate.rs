use super::{PluginDescriptor, PluginScanReport, bundled_instruments};
use crate::{
    effects::{AudioEffect, EffectSettings},
    model::{PluginRef, Project},
    strings::{NOCTAVE_BASS_CLASS, NOCTAVE_GUITAR_CLASS, SAMPLED_BASS_CLASS, SAMPLED_GUITAR_CLASS},
};
use std::{cell::OnceCell, path::Path};

#[derive(Default)]
pub struct ProjectRelink {
    pub relinked: usize,
    pub replaced: usize,
    pub missing: usize,
}

impl ProjectRelink {
    pub fn changed(&self) -> bool {
        self.relinked > 0 || self.replaced > 0
    }
}

fn replacement(class: &str) -> Option<&'static str> {
    if class.eq_ignore_ascii_case(NOCTAVE_GUITAR_CLASS) {
        Some(SAMPLED_GUITAR_CLASS)
    } else if class.eq_ignore_ascii_case(NOCTAVE_BASS_CLASS) {
        Some(SAMPLED_BASS_CLASS)
    } else {
        None
    }
}

pub(super) fn is_retired(class: &str) -> bool {
    replacement(class).is_some()
}

fn cached_catalog(directory: &Path) -> Vec<PluginDescriptor> {
    std::fs::read(directory.join("plugins-cache.json"))
        .ok()
        .and_then(|data| serde_json::from_slice::<PluginScanReport>(&data).ok())
        .map_or_else(Vec::new, |report| report.plugins)
}

pub(crate) fn relink_for_export(project: &mut Project, directory: &Path, current: &Path) {
    let mut catalog = cached_catalog(current);
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = exe.parent().filter(|root| *root != current)
    {
        catalog.extend(cached_catalog(root));
    }
    if relink_project(project, directory, &catalog).missing > 0 {
        let scanned = super::scan_plugins(&super::default_search_paths());
        relink_project(project, directory, &scanned);
    }
}

fn effect_reference(effect: &mut AudioEffect) -> Option<&mut PluginRef> {
    let EffectSettings::Vst3 { plugin } = &mut effect.settings else {
        return None;
    };
    Some(plugin)
}

fn references(project: &mut Project) -> impl Iterator<Item = &mut PluginRef> {
    let tracks = project.tracks.iter_mut().flat_map(|track| {
        track
            .plugin
            .iter_mut()
            .chain(track.external_drum_legacy_plugin.iter_mut())
            .chain(track.effects.iter_mut().filter_map(effect_reference))
    });
    let buses = project
        .routing
        .buses
        .iter_mut()
        .flat_map(|bus| bus.effects.iter_mut().filter_map(effect_reference));
    tracks.chain(buses).chain(
        project
            .master_effects
            .iter_mut()
            .filter_map(effect_reference),
    )
}

/// Keep presets and parameter edits when a processor class has only moved.
/// The two retired instruments use a distinct format and start on a sampled preset.
pub fn relink_project(
    project: &mut Project,
    directory: &Path,
    catalog: &[PluginDescriptor],
) -> ProjectRelink {
    let bundled = OnceCell::new();
    let mut report = ProjectRelink::default();
    for reference in references(project) {
        let old = Path::new(&reference.path);
        let resolved = if old.is_absolute() {
            old.to_owned()
        } else {
            directory.join(old)
        };
        let replacement = replacement(&reference.class_id);
        if replacement.is_none() && resolved.exists() {
            if old != resolved {
                reference.path = resolved.to_string_lossy().into_owned();
                report.relinked += 1;
            }
            continue;
        }
        let class = replacement.unwrap_or(&reference.class_id);
        let current = bundled
            .get_or_init(|| bundled_instruments().collect::<Vec<_>>())
            .iter()
            .chain(catalog)
            .find(|candidate| {
                candidate.class_id.eq_ignore_ascii_case(class) && candidate.path.exists()
            });
        if let Some(current) = current {
            reference.path = current.path.to_string_lossy().into_owned();
            if replacement.is_some() {
                reference.class_id = current.class_id.clone();
                reference.name = current.name.clone();
                reference.state.clear();
                reference.parameters.clear();
                report.replaced += 1;
            } else {
                report.relinked += 1;
            }
        } else {
            report.missing += 1;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackKind;

    #[test]
    fn relinks_instrument_and_effect_by_class_and_replaces_only_retired_state() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str, class: &str| {
            let path = dir.path().join(format!("{name}.vst3"));
            std::fs::create_dir(&path).unwrap();
            PluginDescriptor {
                path,
                name: name.into(),
                class_id: class.into(),
                vendor: String::new(),
                category: "Instrument".into(),
            }
        };
        let instrument = make("Moved instrument", "0123456789abcdef0123456789abcdef");
        let effect = make("Moved effect", "1123456789abcdef0123456789abcdef");
        let bass = make("Noctave Bass", SAMPLED_BASS_CLASS);
        let wrong_class = make("Original instrument", "2123456789abcdef0123456789abcdef");
        let saved = |name: &str, class: &str| PluginRef {
            path: dir
                .path()
                .join("previous.vst3")
                .to_string_lossy()
                .into_owned(),
            name: name.into(),
            class_id: class.to_uppercase(),
            state: vec![3, 1, 4],
            parameters: [(7, 0.4)].into(),
        };
        let mut project = Project::new();
        let midi = project.add_track(TrackKind::Midi);
        let legacy = project.add_track(TrackKind::Midi);
        project.find_track_mut(midi).unwrap().plugin =
            Some(saved("Original instrument", &instrument.class_id));
        project.master_effects.push(AudioEffect::vst3(saved(
            "Original effect",
            &effect.class_id,
        )));
        let retiring = project.find_track_mut(legacy).unwrap();
        retiring.plugin = Some(saved("Noctave Bass", NOCTAVE_BASS_CLASS));
        retiring.plugin.as_mut().unwrap().path = wrong_class.path.to_string_lossy().into_owned();

        let report = relink_project(
            &mut project,
            dir.path(),
            &[wrong_class, instrument.clone(), effect.clone(), bass],
        );
        assert_eq!(
            (report.relinked, report.replaced, report.missing),
            (2, 1, 0)
        );
        let plugin = project.find_track(midi).unwrap().plugin.as_ref().unwrap();
        assert_eq!(Path::new(&plugin.path), instrument.path);
        assert_eq!(plugin.state, [3, 1, 4]);
        assert_eq!(plugin.parameters.get(&7), Some(&0.4));
        let EffectSettings::Vst3 { plugin } = &project.master_effects[0].settings else {
            panic!()
        };
        assert_eq!(Path::new(&plugin.path), effect.path);
        assert_eq!(plugin.state, [3, 1, 4]);
        let plugin = project.find_track(legacy).unwrap().plugin.as_ref().unwrap();
        assert_eq!(plugin.class_id, SAMPLED_BASS_CLASS);
        assert!(plugin.state.is_empty() && plugin.parameters.is_empty());
    }
}
