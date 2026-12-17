use super::orchestra::{self, Legacy};
use super::{PluginDescriptor, PluginScanReport, bundled_instruments};
use crate::{
    effects::{AudioEffect, EffectSettings},
    model::{PluginRef, Project},
    strings::{NOCTAVE_BASS_CLASS, NOCTAVE_GUITAR_CLASS, SAMPLED_BASS_CLASS, SAMPLED_GUITAR_CLASS},
};
use std::{cell::OnceCell, collections::HashMap, path::Path};

#[derive(Default)]
pub struct ProjectRelink {
    pub relinked: usize,
    pub replaced: usize,
    pub migrated_sections: usize,
    pub missing: usize,
}

impl ProjectRelink {
    pub fn changed(&self) -> bool {
        self.relinked > 0 || self.replaced > 0 || self.migrated_sections > 0
    }
}

fn old_section(class: &str) -> Option<&'static Legacy> {
    orchestra::LEGACY
        .iter()
        .find(|s| s.class.eq_ignore_ascii_case(class))
}

fn migrate_orchestra(reference: &mut PluginRef, section: &Legacy) {
    // The processor and controller both accept the original state headers.
    // Keep the host blob opaque. Only newer edits use normalized parameter IDs.
    let mut edits = std::mem::take(&mut reference.parameters);
    let program = edits.remove(&0);
    for (old_id, value) in edits {
        if let Some(&id) = section.ids.get(old_id as usize) {
            reference.parameters.insert(id as u32, value);
        }
    }
    if let Some(value) = program {
        reference.parameters.insert(0, section.normalized(value));
    } else if reference.state.is_empty() {
        reference.parameters.insert(0, section.normalized(0.));
    }
    reference.class_id = orchestra::CLASS.into();
    reference.name = orchestra::NAME.into();
}

fn replacement(class: &str) -> Option<&'static str> {
    if old_section(class).is_some() {
        Some(orchestra::CLASS)
    } else if class.eq_ignore_ascii_case(NOCTAVE_GUITAR_CLASS) {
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
        && let Some(root) = exe.parent()
    {
        let data = crate::app_paths::installed_data_dir(root);
        for directory in [data.as_deref(), Some(root)].into_iter().flatten() {
            if directory != current {
                catalog.extend(cached_catalog(directory));
            }
        }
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

fn update_paths_preserving_caches(
    project: &mut Project,
    mut paths: HashMap<usize, (String, Option<&Legacy>)>,
) {
    let mut frozen_tracks = Vec::new();
    let mut frozen_regions = Vec::new();
    for (index, track) in project.tracks.iter().enumerate() {
        if track
            .render_cache
            .as_ref()
            .is_some_and(|cache| cache.signature == project.render_signature(track))
        {
            frozen_tracks.push(index);
        }
        let valid_regions = project.valid_region_caches(track);
        for (region_index, cache) in track.region_caches.iter().enumerate() {
            if valid_regions
                .iter()
                .any(|&valid| std::ptr::eq(valid, cache))
            {
                frozen_regions.push((index, region_index));
            }
        }
    }

    for (index, reference) in references(project).enumerate() {
        if let Some((path, migration)) = paths.remove(&index) {
            if let Some(section) = migration {
                migrate_orchestra(reference, section);
            }
            reference.path = path;
        }
    }
    // Cache signatures include plug-in paths and may depend on several tracks,
    // as with shared drums. Rebase only caches valid before compatible moves.
    for index in frozen_tracks {
        let signature = project.render_signature(&project.tracks[index]);
        project.tracks[index]
            .render_cache
            .as_mut()
            .unwrap()
            .signature = signature;
    }
    for (index, region_index) in frozen_regions {
        let track = &project.tracks[index];
        let cache = &track.region_caches[region_index];
        let signature = project.region_render_signature(
            track,
            cache.kind,
            cache.region_id,
            cache.start_beat,
            cache.end_beat,
        );
        project.tracks[index].region_caches[region_index].signature = signature;
    }
}

/// Keep presets and parameter edits when a processor class has only moved.
/// Orchestra can restore all four section states. Only the old synth guitar/bass reset.
pub fn relink_project(
    project: &mut Project,
    directory: &Path,
    catalog: &[PluginDescriptor],
) -> ProjectRelink {
    let bundled = OnceCell::new();
    let mut report = ProjectRelink::default();
    let mut paths = HashMap::new();
    let mut replacements = HashMap::new();
    for (index, reference) in references(project).enumerate() {
        let old = Path::new(&reference.path);
        let resolved = if old.is_absolute() {
            old.to_owned()
        } else {
            directory.join(old)
        };
        let replacement = replacement(&reference.class_id);
        if replacement.is_none() && resolved.exists() {
            if old != resolved {
                paths.insert(index, (resolved.to_string_lossy().into_owned(), None));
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
            let section = old_section(&reference.class_id);
            if replacement.is_some() && section.is_none() {
                replacements.insert(index, current.clone());
            } else {
                report.migrated_sections += usize::from(section.is_some());
                paths.insert(
                    index,
                    (current.path.to_string_lossy().into_owned(), section),
                );
            }
        } else {
            report.missing += 1;
        }
    }
    report.relinked = paths.len() - report.migrated_sections;
    report.replaced = replacements.len();
    if !paths.is_empty() {
        update_paths_preserving_caches(project, paths);
    }
    if !replacements.is_empty() {
        for (index, reference) in references(project).enumerate() {
            if let Some(current) = replacements.remove(&index) {
                reference.path = current.path.to_string_lossy().into_owned();
                reference.class_id = current.class_id;
                reference.name = current.name;
                reference.state.clear();
                reference.parameters.clear();
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{TrackKind, TrackRenderCache};

    #[test]
    fn orchestra_relinks_each_section_once_with_opaque_state_edits_and_valid_freezes() {
        let dir = tempfile::tempdir().unwrap();
        let descriptor = PluginDescriptor {
            path: dir.path().join("Noctave Orchestra.vst3"),
            name: orchestra::NAME.into(),
            class_id: orchestra::CLASS.into(),
            vendor: "Noctave Lab".into(),
            category: "Instrument|Sampler".into(),
        };
        std::fs::create_dir(&descriptor.path).unwrap();
        for family in &orchestra::LEGACY {
            let mut project = Project::new();
            let id = project.add_track(TrackKind::Midi);
            let mut blob = vec![14, 2, 3, 0];
            blob.extend_from_slice(family.magic);
            let original = PluginRef {
                name: family.name.into(),
                class_id: family.class.to_ascii_lowercase(),
                path: dir.path().join("missing.vst3").display().to_string(),
                state: blob.clone(),
                parameters: [(2, 0.7)].into(),
            };
            project.find_track_mut(id).unwrap().plugin = Some(original.clone());
            let signature = project.render_signature(project.find_track(id).unwrap());
            project.find_track_mut(id).unwrap().render_cache = Some(TrackRenderCache {
                path: "assets/audio/frozen.wav".into(),
                signature,
                length_beats: 4.,
                storage: Default::default(),
            });
            let relink = || std::slice::from_ref(&descriptor);
            let report = relink_project(&mut project, dir.path(), relink());
            assert_eq!(
                (report.migrated_sections, report.replaced, report.missing),
                (1, 0, 0)
            );
            let track = project.find_track(id).unwrap();
            let converted = track.plugin.as_ref().unwrap();
            assert_eq!(converted.class_id, orchestra::CLASS);
            assert_eq!(converted.state, blob);
            assert_eq!(converted.parameters, [(family.ids[2] as u32, 0.7)].into());
            assert_eq!(
                track.render_cache.as_ref().unwrap().signature,
                project.render_signature(track)
            );
            assert!(!relink_project(&mut project, dir.path(), relink()).changed());

            for program in [None, Some(1.0)] {
                let mut empty = original.clone();
                empty.state.clear();
                if let Some(value) = program {
                    empty.parameters.insert(0, value);
                }
                migrate_orchestra(&mut empty, family);
                let expected = family.first
                    + if program.is_some() {
                        family.count - 1
                    } else {
                        0
                    };
                assert_eq!(
                    empty.parameters[&0],
                    expected as f64 / (orchestra::PROGRAMS - 1) as f64
                );
            }
        }
    }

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
        for id in [midi, legacy] {
            let signature = project.render_signature(project.find_track(id).unwrap());
            project.find_track_mut(id).unwrap().render_cache = Some(TrackRenderCache {
                path: "assets/audio/frozen.wav".into(),
                signature,
                length_beats: 4.0,
                storage: Default::default(),
            });
        }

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
        let current = project.find_track(midi).unwrap();
        assert_eq!(
            current.render_cache.as_ref().unwrap().signature,
            project.render_signature(current)
        );
        let replaced = project.find_track(legacy).unwrap();
        assert_ne!(
            replaced.render_cache.as_ref().unwrap().signature,
            project.render_signature(replaced)
        );
    }
}
