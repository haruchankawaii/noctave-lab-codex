use super::*;

impl App {
    /// Match Note Off to the oldest outstanding press. Cancelled string routes
    /// remain in this queue until their physical key is released, so that an
    /// old release cannot terminate a newer press routed to another string.
    pub(super) fn consume_midi_note_routes(&mut self, channel: u8, pitch: u8) -> Vec<Uuid> {
        self.note_routes
            .get_mut(&(channel, pitch))
            .and_then(|routes| (!routes.is_empty()).then(|| routes.remove(0)))
            .unwrap_or_default()
    }

    /// Standard MIDI instruments keep their routing. String instruments need
    /// an explicitly chosen string; changing tabs does not disconnect it.
    pub(super) fn string_midi_target(&self, track: Uuid, pitch: Option<u8>) -> bool {
        let Some(target) = self.ui.project.find_track(track) else {
            return false;
        };
        if target.string_layout.is_none() {
            return true;
        }
        self.ui
            .active_string_midi_range()
            .is_some_and(|(id, _, low, high)| {
                id == track && pitch.is_none_or(|pitch| (low..=high).contains(&pitch))
            })
    }

    pub(super) fn sync_string_midi_focus(&mut self) {
        self.ui.reconcile_string_midi_focus();
        let focus = self.ui.active_string_midi_range();
        if self.string_midi_focus == focus {
            return;
        }
        if let Some((track, _, _, _)) = self.string_midi_focus {
            let beat = self.position();
            let channels: HashSet<_> = self
                .live_notes
                .held
                .keys()
                .filter_map(|(id, source, _)| {
                    if *id == track
                        && let NoteSource::Midi(channel) = source
                    {
                        Some(*channel)
                    } else {
                        None
                    }
                })
                .chain(
                    self.sustained
                        .iter()
                        .filter_map(|(id, ch)| (*id == track).then_some(*ch)),
                )
                .collect();
            for channel in channels {
                for pitch in self.live_notes.release_channel(track, channel) {
                    if let Some(take) = self.takes.get_mut(&track) {
                        take.capture(pitch, 0.0, false, beat);
                    }
                    if let Some(engine) = &self.engine {
                        engine.note(track, pitch, 0.0, false);
                    }
                }
            }
            self.sustained.retain(|(id, _)| *id != track);
            self.deferred.retain(|(id, _, _), _| *id != track);
            // Keep empty route entries as tombstones: a later old NoteOff must
            // not pop a newer NoteOn on another track/string for the same key.
            for routes in self.note_routes.values_mut() {
                for route in routes {
                    route.retain(|id| *id != track);
                }
            }
        }
        self.string_midi_focus = focus;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{event, offline_app, take};
    use egui::{Pos2, Rect, Vec2};

    fn frame(
        ctx: &egui::Context,
        app: &mut App,
        pointer: Option<Pos2>,
        pressed: Option<bool>,
    ) -> egui::FullOutput {
        let mut events = Vec::new();
        if let Some(pointer) = pointer {
            events.push(egui::Event::PointerMoved(pointer));
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos: pointer,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
        }
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1366.0, 900.0))),
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                app.ui.show(ctx, &AudioView::default());
            },
        )
    }

    fn label_center(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            egui::epaint::Shape::Vec(shapes) => {
                shapes.iter().find_map(|shape| label_center(shape, label))
            }
            _ => None,
        }
    }

    fn label(output: &egui::FullOutput, text: &str) -> Pos2 {
        output
            .shapes
            .iter()
            .find_map(|shape| label_center(&shape.shape, text))
            .unwrap_or_else(|| panic!("Missing String roll control: {text}"))
    }

    fn click(ctx: &egui::Context, app: &mut App, pointer: Pos2) {
        frame(ctx, app, Some(pointer), Some(true));
        frame(ctx, app, Some(pointer), Some(false));
    }

    fn choose_string(ctx: &egui::Context, app: &mut App, string: Option<u8>) {
        const CHOICES: [&str; 5] = [
            "String 5 · B0",
            "String 4 · E1",
            "String 3 · A1",
            "String 2 · D2",
            "String 1 · G2",
        ];
        let current = app
            .ui
            .active_string_midi_range()
            .map_or("All strings", |(_, string, _, _)| CHOICES[string as usize]);
        let output = frame(ctx, app, None, None);
        click(ctx, app, label(&output, current));
        let popup = frame(ctx, app, None, None);
        let requested = string.map_or("All strings", |string| CHOICES[string as usize]);
        click(ctx, app, label(&popup, requested));
        for _ in 0..3 {
            frame(ctx, app, None, None);
        }
        let actual = app
            .ui
            .active_string_midi_range()
            .map(|(_, string, _, _)| string);
        assert_eq!(
            actual, string,
            "The real dropdown must establish MIDI focus"
        );
    }

    fn fixture() -> (tempfile::TempDir, egui::Context, App, Uuid, Uuid) {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let strings = app.ui.project.add_track(TrackKind::Midi);
        let normal = app.ui.project.add_track(TrackKind::Midi);
        let target = app.ui.project.find_track_mut(strings).unwrap();
        target.string_layout =
            noctave_lab::strings::noctave_default_layout(noctave_lab::strings::NOCTAVE_BASS_CLASS);
        target.armed = true;
        let clip = Clip::midi("Controller string test", 0.0, 8.0, Vec::new());
        let clip_id = clip.id;
        target.clips.push(clip);
        app.ui.project.find_track_mut(normal).unwrap().armed = true;
        app.ui.select_clip(clip_id);
        app.takes.insert(strings, take(strings, 0.0));
        app.takes.insert(normal, take(normal, 0.0));
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        for _ in 0..3 {
            frame(&ctx, &mut app, None, None);
        }
        assert_eq!(app.ui.active_string_midi_range(), None);
        (directory, ctx, app, strings, normal)
    }

    fn on(pitch: u8) -> midi_io::MidiEvent {
        event(MidiMessage::NoteOn {
            channel: 0,
            pitch,
            velocity: 0.65,
        })
    }

    fn off(pitch: u8) -> midi_io::MidiEvent {
        event(MidiMessage::NoteOff { channel: 0, pitch })
    }

    #[test]
    fn overview_blocks_string_controller_without_blocking_normal_armed_tracks() {
        let (_directory, _ctx, mut app, strings, normal) = fixture();
        app.route_midi_events(vec![on(33), on(90)]);
        assert_eq!(app.live_notes.pitches(), vec![(normal, 33), (normal, 90)]);
        assert!(app.takes[&strings].active.is_empty());
        app.route_midi_events(vec![off(33), off(90)]);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.takes[&strings].notes.is_empty());
        assert_eq!(app.takes[&normal].notes.len(), 2);
    }

    #[test]
    fn dropdown_detail_routes_only_inclusive_range_and_records_authored_string() {
        let (_directory, ctx, mut app, strings, normal) = fixture();
        choose_string(&ctx, &mut app, Some(2));
        assert_eq!(
            app.ui.active_string_midi_range(),
            Some((strings, 2, 33, 57))
        );
        for pitch in [32, 33, 57, 58] {
            app.route_midi_events(vec![on(pitch), off(pitch)]);
        }
        let captured = &app.takes[&strings].notes;
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].pitch, 33);
        assert_eq!(
            captured[0].string_position,
            Some(StringPosition { string: 2, fret: 0 })
        );
        assert_eq!(captured[1].pitch, 57);
        assert_eq!(
            captured[1].string_position,
            Some(StringPosition {
                string: 2,
                fret: 24
            })
        );
        assert_eq!(app.takes[&normal].notes.len(), 4);
        assert!(
            app.takes[&normal]
                .notes
                .iter()
                .all(|note| note.string_position.is_none())
        );
        assert!(app.live_notes.pitches().is_empty());
        app.stop_recording();
        let notes: Vec<_> = app
            .ui
            .project
            .find_track(strings)
            .unwrap()
            .clips
            .iter()
            .flat_map(Clip::effective_notes)
            .collect();
        assert_eq!(notes.len(), 2);
        assert_eq!(
            notes[0].string_position,
            Some(StringPosition { string: 2, fret: 0 })
        );
        assert_eq!(
            notes[1].string_position,
            Some(StringPosition {
                string: 2,
                fret: 24
            })
        );
    }

    #[test]
    fn changing_detail_releases_string_held_notes_sustain_and_preserves_other_tracks() {
        let (_directory, ctx, mut app, strings, normal) = fixture();
        choose_string(&ctx, &mut app, Some(2));
        app.route_midi_events(vec![
            on(40),
            event(MidiMessage::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            }),
            off(40),
            on(43),
        ]);
        assert!(app.sustained.contains(&(strings, 0)));
        assert!(app.deferred.contains_key(&(strings, 0, 40)));
        choose_string(&ctx, &mut app, Some(3));
        app.route_midi_events(Vec::new());
        assert!(
            !app.live_notes
                .pitches()
                .iter()
                .any(|(track, _)| *track == strings)
        );
        assert!(app.takes[&strings].active.is_empty());
        assert_eq!(app.takes[&strings].notes.len(), 2);
        assert!(!app.sustained.contains(&(strings, 0)));
        assert!(!app.deferred.keys().any(|(track, _, _)| *track == strings));
        assert!(app.live_notes.pitches().contains(&(normal, 40)));
        assert!(app.live_notes.pitches().contains(&(normal, 43)));
        assert!(app.sustained.contains(&(normal, 0)));
        assert!(app.deferred.contains_key(&(normal, 0, 40)));
    }

    #[test]
    fn stale_note_off_after_string_change_does_not_release_the_new_string_note() {
        let (_directory, ctx, mut app, strings, normal) = fixture();
        app.ui.project.find_track_mut(normal).unwrap().armed = false;
        choose_string(&ctx, &mut app, Some(2));
        app.route_midi_events(vec![on(40)]);
        choose_string(&ctx, &mut app, Some(3));
        app.route_midi_events(Vec::new());
        // A clip edit or project synchronization must keep the cancelled key's
        // route until its old Note Off arrives.
        app.sync();
        app.route_midi_events(vec![on(40)]);
        assert_eq!(app.takes[&strings].notes.len(), 1);
        assert_eq!(
            app.takes[&strings].positions[&40],
            StringPosition { string: 3, fret: 2 }
        );
        app.route_midi_events(vec![off(40)]);
        assert!(app.live_notes.pitches().contains(&(strings, 40)));
        assert!(app.takes[&strings].active.contains_key(&40));
        app.route_midi_events(vec![off(40)]);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.takes[&strings].active.is_empty());
        assert_eq!(app.takes[&strings].notes.len(), 2);
        assert_eq!(
            app.takes[&strings].notes[1].string_position,
            Some(StringPosition { string: 3, fret: 2 })
        );
    }

    #[test]
    fn stale_mixed_route_releases_original_normal_reference_and_preserves_new_route() {
        let (_directory, ctx, mut app, strings, normal) = fixture();
        choose_string(&ctx, &mut app, Some(2));
        app.route_midi_events(vec![on(40)]);
        choose_string(&ctx, &mut app, Some(3));
        app.route_midi_events(vec![on(40), off(40)]);
        assert!(app.live_notes.pitches().contains(&(strings, 40)));
        assert!(app.live_notes.pitches().contains(&(normal, 40)));
        assert_eq!(app.live_notes.held[&(normal, NoteSource::Midi(0), 40)], 1);
        assert!(app.takes[&strings].active.contains_key(&40));
        app.route_midi_events(vec![off(40)]);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.takes[&strings].active.is_empty());
        assert!(app.takes[&normal].active.is_empty());
    }

    #[test]
    fn returning_to_overview_releases_string_input_and_keeps_normal_controller_playable() {
        let (_directory, ctx, mut app, strings, normal) = fixture();
        choose_string(&ctx, &mut app, Some(2));
        app.route_midi_events(vec![on(40)]);
        choose_string(&ctx, &mut app, None);
        app.route_midi_events(vec![on(50)]);
        assert!(app.takes[&strings].active.is_empty());
        assert_eq!(app.takes[&strings].notes.len(), 1);
        assert!(
            !app.live_notes
                .pitches()
                .iter()
                .any(|(track, _)| *track == strings)
        );
        assert!(app.live_notes.pitches().contains(&(normal, 40)));
        assert!(app.live_notes.pitches().contains(&(normal, 50)));
        app.route_midi_events(vec![off(40), off(50)]);
        assert!(app.live_notes.pitches().is_empty());
    }

    #[test]
    fn connected_string_remains_playable_when_unarmed_and_another_track_is_selected() {
        let (_directory, ctx, mut app, strings, normal) = fixture();
        choose_string(&ctx,&mut app,Some(2));
        for track in &mut app.ui.project.tracks { track.armed = false; }
        app.takes.clear();
        app.ui.select_track(normal);
        frame(&ctx,&mut app,None,None);
        app.route_midi_events(vec![on(33),on(57),on(58)]);
        assert!(app.live_notes.pitches().contains(&(strings,33)));
        assert!(app.live_notes.pitches().contains(&(strings,57)));
        assert!(!app.live_notes.pitches().contains(&(strings,58)));
        app.route_midi_events(vec![off(33),off(57),off(58)]);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.takes.is_empty());
    }
}
