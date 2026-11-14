//! Screenshot-only setup using real UI and generated, non-personal guide files.
use super::*;

impl App {
    pub(super) fn prepare_humming_guide(&mut self, stage: &str) {
        let idea = self
            .ui
            .project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Idea)
            .map(|track| track.id);
        let instrument = self
            .ui
            .project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Midi && track.has_pitched_instrument())
            .map(|track| track.id);
        if let (Some(idea), Some(instrument)) = (idea, instrument)
            && matches!(stage, "04-piano-preview" | "03-pretty" | "02-analyzed")
        {
            self.ui.register_idea_preview_instrument(idea, instrument);
            self.ui.prepare_idea_preview_instrument(idea, instrument);
        }
        if stage == "06-harmony" {
            if let Some(idea) = idea {
                self.ui.select_track(idea);
            }
            self.ui.open_harmony();
            let result = harmony::generate(&self.ui.project, &self.ui.project.harmony_generation);
            self.ui.set_harmony_result(result);
        }
        // Only descriptor metadata is needed to show the browser. No third-party
        // editor or audio device is opened by this offline guide setup.
        for track in &self.ui.project.tracks {
            if let Some(reference) = &track.plugin
                && !self.plugins.iter().any(|plugin| {
                    plugin.path.to_string_lossy() == reference.path
                        && plugin.class_id == reference.class_id
                })
            {
                self.plugins.push(plugins::PluginDescriptor {
                    path: reference.path.clone().into(),
                    class_id: reference.class_id.clone(),
                    name: "BBC Symphony Orchestra".into(),
                    vendor: "Spitfire Audio".into(),
                    category: "Instrument|Sampler".into(),
                });
            }
        }
        if stage == "04-piano-preview" {
            self.ui.prepare_library_search_screenshot("BBC");
        }
        if stage == "07-applied-chords" {
            self.ui.prepare_arrangement_overview_screenshot();
        }
        self.message = "Contoh panduan · humming sintetis · 120 BPM · tanpa perangkat audio".into();
    }
}
