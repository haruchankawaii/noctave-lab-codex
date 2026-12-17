//! Wide Library view. Only entries with an existing host load action are exposed.
//! Bundled instruments use their factory catalog. Other VST programs stay in their editor.
use super::library::set_expanded;
use crate::audition::{Bank, Sound, banks};
use crate::drums::DrumPreset;
use crate::effects::EffectKind;
use crate::model::{PluginRef, TrackKind};
use crate::phosphor::regular as icons;
use crate::synth::NativeInstrument;
use crate::synth::SynthPreset;
use crate::theme::{self, colors};
use crate::ui::{AudioView, BottomTab, DawUi, UiAction, UiPlugin};
use eframe::egui::{self, Align2, Id, Sense, Stroke, Ui};

#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    Presets,
    Favorites,
    Recent,
    Instruments,
    Effects,
    Plugins,
}
#[derive(Clone, Default)]
struct Browser {
    filter: Filter,
    query: String,
    selected: Option<Id>,
    last_click: Option<(Id, f64)>,
    history: super::preferences::LibraryHistory,
    instrument: Option<String>,
}
#[derive(Clone, Copy)]
enum Entry<'a> {
    Synth(SynthPreset),
    Kit(DrumPreset),
    Effect(EffectKind),
    Plugin(&'a UiPlugin),
    Program(&'a UiPlugin, &'static Bank, usize),
}
impl Entry<'_> {
    fn id(self) -> Id {
        match self {
            Self::Plugin(p) => Id::new(("plugin", &p.class_id)),
            Self::Program(p, _, i) => Id::new(("factory", &p.class_id, i as u32)),
            _ => {
                let (title, source, _, _) = self.details();
                Id::new((title, source))
            }
        }
    }
    fn details(&self) -> (&str, &str, &str, &str) {
        match self {
            Self::Synth(p) => (p.name(), "Noctave Synth", "Synth", icons::PIANO_KEYS),
            Self::Kit(p) => (p.name(), "Noctave Drums", "Drums", icons::METRONOME),
            Self::Effect(e) => (e.name(), "Noctave Lab", "Audio FX", super::effect_icon(*e)),
            Self::Program(p, bank, i) => (
                &bank.names[*i],
                &p.name,
                if p.class_id == crate::plugins::orchestra::CLASS {
                    crate::plugins::orchestra::family(*i)
                } else {
                    p.name.strip_prefix("Noctave ").unwrap_or("VST3")
                },
                icons::PIANO_KEYS,
            ),
            Self::Plugin(p) => (
                &p.name,
                if p.vendor.is_empty() {
                    "VST3"
                } else {
                    &p.vendor
                },
                if p.is_effect { "VST3 FX" } else { "VST3" },
                icons::PLUG,
            ),
        }
    }
    fn is_fx(&self) -> bool {
        matches!(self, Self::Effect(_)) || matches!(self,Self::Plugin(p) if p.is_effect)
    }
    fn matches(&self, state: &Browser, query: &str) -> bool {
        let scope = match state.filter {
            Filter::Recent => state.history.recent.contains(&self.id().value()),
            Filter::Favorites => state.history.favorites.contains(&self.id().value()),
            Filter::Presets => {
                matches!(self, Self::Synth(_) | Self::Kit(_) | Self::Program(..))
                    && state
                        .instrument
                        .as_ref()
                        .is_none_or(|name| self.details().1 == name)
            }
            Filter::Instruments => !self.is_fx() && !matches!(self, Self::Program(..)),
            Filter::Effects => self.is_fx(),
            Filter::Plugins => matches!(self, Self::Plugin(_)),
        };
        let (name, source, kind, _) = self.details();
        scope
            && (query.is_empty()
                || [name, source, kind]
                    .iter()
                    .any(|v| v.to_lowercase().contains(query)))
    }
    fn sound(self) -> Option<Sound> {
        match self {
            Self::Program(p, _, index) => Some(Sound::Program {
                class_id: p.class_id.clone(),
                index,
            }),
            Self::Synth(p) => Some(Sound::Native(NativeInstrument::Synth(p.settings()))),
            Self::Kit(p) => Some(Sound::Native(NativeInstrument::Drums(Box::new(
                p.settings(),
            )))),
            _ => None,
        }
    }
    fn load(self, s: &mut DawUi, actions: &mut Vec<UiAction>) {
        let track = s.selected_track.filter(|id| {
            s.project
                .find_track(*id)
                .is_some_and(|t| t.kind == TrackKind::Midi)
        });
        let node = super::active_mixer_node(s);
        match self {
            Self::Synth(p) => actions.push(UiAction::LoadNativeSynth {
                track,
                settings: p.settings(),
            }),
            Self::Kit(p) => actions.push(UiAction::LoadNativeDrums {
                track,
                settings: Box::new(p.settings()),
            }),
            Self::Effect(e) => super::add_native_effect(s, node, e, actions),
            Self::Plugin(p) if p.is_effect => super::add_vst_effect(s, node, p, actions),
            Self::Plugin(p) | Self::Program(p, _, _) => {
                let plugin = PluginRef {
                    path: p.path.clone(),
                    class_id: p.class_id.clone(),
                    name: p.name.clone(),
                    state: Vec::new(),
                    parameters: if let Self::Program(_, bank, i) = self {
                        [(bank.param, bank.value(i))].into()
                    } else {
                        Default::default()
                    },
                };
                actions.push(if let Some(track) = track {
                    UiAction::LoadPlugin { track, plugin }
                } else {
                    UiAction::AddInstrumentTrack { plugin }
                });
            }
        }
        s.show_bottom_dock = true;
        s.bottom_tab = if self.is_fx() {
            BottomTab::Efek
        } else {
            BottomTab::Instrumen
        };
    }
}

pub(super) fn show(s: &mut DawUi, ui: &mut Ui, a: &AudioView, actions: &mut Vec<UiAction>) {
    let key = Id::new("studio_browser");
    let mut browser = ui
        .data_mut(|d| d.remove_temp::<Browser>(key))
        .unwrap_or_else(|| Browser {
            history: super::preferences::history(ui.ctx()),
            ..Default::default()
        });
    let mut changed = false;
    let compact = ui.available_width() < 750.;
    let mut load = None;
    let mut reset_scroll = false;
    egui::SidePanel::left("studio_categories")
        .exact_width(if compact { 148. } else { 214. })
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(colors().side).inner_margin(12))
        .show_inside(ui, |ui| {
            ui.add_space(6.);
            ui.label(theme::text_bold("Library", 15., colors().text));
            ui.add_space(12.);
            ui.separator();
            ui.add_space(6.);
            for (scope, icon, name) in [
                (Filter::Favorites, icons::STAR, "Favorites"),
                (
                    Filter::Recent,
                    icons::ARROW_COUNTER_CLOCKWISE,
                    "Recently used",
                ),
                (Filter::Presets, icons::PIANO_KEYS, "Presets"),
                (Filter::Instruments, icons::WAVEFORM, "Instruments"),
                (Filter::Effects, icons::SLIDERS, "Audio effects"),
                (Filter::Plugins, icons::PLUG, "Plug-ins"),
            ] {
                if scope == Filter::Presets {
                    ui.add_space(4.);
                    ui.separator();
                    ui.add_space(6.);
                }
                let selected = browser.filter == scope;
                let fg = if selected {
                    colors().accent
                } else {
                    colors().secondary
                };
                let (button, response) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
                if selected || response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(
                        button,
                        5,
                        if selected {
                            colors().soft
                        } else {
                            colors().raised
                        },
                    );
                }
                ui.painter().text(
                    button.left_center() + egui::vec2(16., 0.),
                    Align2::CENTER_CENTER,
                    icon,
                    theme::font_regular(16.),
                    fg,
                );
                ui.painter().text(
                    button.left_center() + egui::vec2(34., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    theme::font_semibold(12.),
                    fg,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        name,
                    )
                });
                if response
                    .on_hover_text(if scope == Filter::Favorites {
                        "Saved favorites"
                    } else {
                        name
                    })
                    .clicked()
                {
                    reset_scroll = true;
                    browser.instrument = None;
                    browser.filter = scope;
                    browser.selected = None;
                    browser.last_click = None;
                    browser.query.clear()
                }
            }
            ui.add_space(10.);
            ui.separator();
            if ui
                .add(egui::Button::new(format!("{}  Dock Library", icons::SIDEBAR)).frame(false))
                .on_hover_text("Drag instruments or effects onto tracks")
                .clicked()
            {
                s.show_library = true;
                set_expanded(ui.ctx(), false)
            }
        });
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(colors().canvas)
                .inner_margin(if compact { 12 } else { 22 }),
        )
        .show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                egui::Frame::NONE
                    .fill(colors().side)
                    .stroke(Stroke::new(1.0_f32, colors().line))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.label(theme::text_regular(
                            icons::MAGNIFYING_GLASS,
                            16.,
                            colors().muted,
                        ));
                        reset_scroll |= ui
                            .add(
                                egui::TextEdit::singleline(&mut browser.query)
                                    .frame(false)
                                    .hint_text("Search this collection")
                                    .desired_width((ui.available_width() - 142.).clamp(64., 410.)),
                            )
                            .changed();
                        let clear = ui.add_visible(
                            !browser.query.is_empty(),
                            egui::Button::new(icons::X).frame(false),
                        );
                        if clear.on_hover_text("Clear search").clicked() {
                            browser.query.clear();
                            reset_scroll = true;
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(icons::X)
                                .frame(false)
                                .min_size(egui::vec2(26., 26.)),
                        )
                        .on_hover_text("Close Library")
                        .clicked()
                    {
                        set_expanded(ui.ctx(), false)
                    }
                    if ui
                        .add(egui::Button::new(icons::ARROW_CLOCKWISE).frame(false))
                        .on_hover_text("Rescan VST3 plug-ins")
                        .clicked()
                    {
                        actions.push(UiAction::ScanPlugins);
                    }
                });
            });
            ui.add_space(8.);
            ui.separator();
            if browser.filter == Filter::Presets {
                ui.horizontal(|ui| {
                    ui.label(theme::text_regular("Instrument", 11.5, colors().muted));
                    egui::ComboBox::from_id_salt("factory_instrument")
                        .selected_text(browser.instrument.as_deref().unwrap_or("All instruments"))
                        .width(204.)
                        .show_ui(ui, |ui| {
                            reset_scroll |= ui
                                .selectable_value(&mut browser.instrument, None, "All instruments")
                                .changed();
                            for name in ["Noctave Synth", "Noctave Drums"].into_iter().chain(
                                banks()
                                    .iter()
                                    .filter(|b| a.plugins.iter().any(|p| p.class_id == b.class))
                                    .map(|b| b.source.as_str()),
                            ) {
                                reset_scroll |= ui
                                    .selectable_value(
                                        &mut browser.instrument,
                                        Some(name.to_owned()),
                                        name,
                                    )
                                    .changed();
                            }
                        });
                });
            }
            let programs = banks()
                .iter()
                .filter_map(|b| {
                    a.plugins
                        .iter()
                        .find(|p| p.class_id == b.class && p.name == b.source && !p.is_effect)
                        .map(|p| (b, p))
                })
                .flat_map(|(b, p)| (0..b.names.len()).map(move |i| Entry::Program(p, b, i)));
            let query = browser.query.trim().to_lowercase();
            let mut entries: Vec<_> = SynthPreset::ALL
                .into_iter()
                .map(Entry::Synth)
                .chain(DrumPreset::ALL.into_iter().map(Entry::Kit))
                .chain(EffectKind::ALL.into_iter().map(Entry::Effect))
                .chain(a.plugins.iter().map(Entry::Plugin))
                .chain(programs)
                .filter(|e| e.matches(&browser, &query))
                .collect();
            if browser.filter == Filter::Recent {
                entries.sort_by_key(|e| {
                    browser
                        .history
                        .recent
                        .iter()
                        .position(|id| *id == e.id().value())
                });
            }
            if reset_scroll {
                browser.last_click = None;
                browser.selected = None;
            }
            let mut follow = None;
            if !ui.ctx().wants_keyboard_input() && !entries.is_empty() {
                let (down, up, enter) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowDown),
                        i.key_pressed(egui::Key::ArrowUp),
                        i.key_pressed(egui::Key::Enter),
                    )
                });
                let current = entries
                    .iter()
                    .position(|e| Some(e.id()) == browser.selected);
                if down || up {
                    let index = current.map_or(0, |j| {
                        if down {
                            (j + 1).min(entries.len() - 1)
                        } else {
                            j.saturating_sub(1)
                        }
                    });
                    browser.selected = Some(entries[index].id());
                    browser.last_click = None;
                    follow = Some(index);
                } else if enter
                    && let Some(i) = current
                    && let Some(sound) = entries[i].sound()
                    && !a.recording
                {
                    actions.push(UiAction::PreviewLibrary(Box::new(sound)));
                }
            }
            ui.horizontal(|ui| {
                ui.label(theme::text_bold(
                    match browser.filter {
                        Filter::Presets => "Factory presets",
                        Filter::Favorites => "Favorites",
                        Filter::Recent => "Recently used",
                        Filter::Instruments => "Instruments",
                        Filter::Effects => "Audio effects",
                        Filter::Plugins => "VST3 plug-ins",
                    },
                    21.,
                    colors().text,
                ));
                ui.label(theme::text_mono(
                    entries.len().to_string(),
                    12.,
                    colors().muted,
                ));
            });
            let list_h = (ui.available_height() - 55.).max(72.);
            egui::Frame::NONE
                .fill(colors().side)
                .stroke(Stroke::new(1.0_f32, colors().line))
                .corner_radius(5)
                .inner_margin(10)
                .show(ui, |ui| {
                    let w = ui.available_width() - 14.;
                    let describe = browser.filter == Filter::Presets
                        && w >= 700.
                        && browser
                            .instrument
                            .as_deref()
                            .is_none_or(|n| n == "Noctave Synth" || n == "Noctave Drums");
                    let split = w * if describe { 0.56 } else { 0.50 };
                    let description = w * 0.28;
                    let third = w * 0.79;
                    let header = ui.allocate_space(egui::vec2(w, 25.)).1;
                    for (x, title) in [
                        (4., "Name"),
                        (description, "Character"),
                        (
                            split,
                            if browser.filter == Filter::Presets {
                                "Instrument"
                            } else {
                                "Source"
                            },
                        ),
                        (third, "Type"),
                    ] {
                        if (x != third || w > 470.) && (x != description || describe) {
                            ui.painter().text(
                                header.left_center() + egui::vec2(x, 0.),
                                Align2::LEFT_CENTER,
                                title,
                                theme::font_semibold(11.),
                                colors().muted,
                            );
                        }
                    }
                    ui.spacing_mut().item_spacing.y = 0.;
                    let row_h = if compact { 35. } else { 43. };
                    if entries.is_empty() {
                        ui.allocate_ui_with_layout(
                            egui::vec2(w, (list_h - 60.).max(44.)),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                let message = match browser.filter {
                                    Filter::Favorites if query.is_empty() => {
                                        "Star an item to keep it here."
                                    }
                                    Filter::Recent if query.is_empty() => {
                                        "Items loaded from this Library will appear here."
                                    }
                                    Filter::Plugins if query.is_empty() => {
                                        "Rescan to find installed VST3 plug-ins."
                                    }
                                    _ => "No matches in this collection.",
                                };
                                ui.label(theme::text_regular(message, 12., colors().muted));
                            },
                        );
                        return;
                    }
                    let mut scroll = egui::ScrollArea::vertical();
                    if let Some(index) = follow {
                        let page = ((list_h - 60.) / row_h).floor().max(1.) as usize;
                        scroll =
                            scroll.vertical_scroll_offset((index / page * page) as f32 * row_h);
                    } else if reset_scroll {
                        scroll = scroll.vertical_scroll_offset(0.);
                    }
                    scroll
                        .id_salt(("collection", browser.filter as u8))
                        .max_height((list_h - 60.).max(44.))
                        .auto_shrink([false, false])
                        .show_rows(ui, row_h, entries.len(), |ui, rows| {
                            for i in rows {
                                let e = entries[i];
                                let id = e.id();
                                let (title, source, kind, glyph) = e.details();
                                let (row, _) =
                                    ui.allocate_exact_size(egui::vec2(w, row_h), Sense::hover());
                                let star = egui::Rect::from_min_max(
                                    row.right_top() - egui::vec2(34., 0.),
                                    row.right_bottom(),
                                );
                                let mut cell = row;
                                cell.max.x = star.left();
                                let r =
                                    ui.interact(cell, ui.id().with(("select", i)), Sense::click());
                                let pin =
                                    ui.interact(star, ui.id().with(("star", i)), Sense::click());
                                if pin.clicked() {
                                    changed = true;
                                    if !browser.history.favorites.remove(&id.value()) {
                                        browser.history.favorites.insert(id.value());
                                    }
                                }
                                // egui's pointer click count spans widgets. A click on
                                // the rail followed by a row click must never load a plug-in.
                                if r.clicked() {
                                    let now = ui.input(|i| i.time);
                                    if r.double_clicked()
                                        && browser.last_click.is_some_and(|(previous, time)| {
                                            previous == id && now - time <= 0.5
                                        })
                                    {
                                        load = Some(e);
                                        browser.last_click = None;
                                    } else {
                                        browser.last_click = Some((id, now));
                                    }
                                    browser.selected = Some(id);
                                }
                                let chosen = browser.selected == Some(id);
                                let painter = ui.painter();
                                if chosen || r.hovered() {
                                    painter.rect_filled(
                                        row,
                                        4,
                                        if chosen {
                                            colors().soft
                                        } else {
                                            colors().raised
                                        },
                                    );
                                }
                                painter.hline(
                                    row.x_range(),
                                    row.top(),
                                    Stroke::new(1.0_f32, colors().line),
                                );
                                let paint = |left: f32, right: f32, text: &str, fg| {
                                    let mut rect = row;
                                    rect.min.x += left;
                                    rect.max.x = row.left() + right;
                                    theme::cell_label(
                                        &painter.with_clip_rect(rect),
                                        rect.left_center(),
                                        rect.right(),
                                        text,
                                        theme::font_regular(12.5),
                                        fg,
                                    );
                                };
                                paint(4., 25., glyph, colors().secondary);
                                if describe {
                                    let (name, character) =
                                        title.split_once(" · ").unwrap_or((title, kind));
                                    paint(31., description - 8., name, colors().text);
                                    paint(description, split - 8., character, colors().secondary);
                                } else {
                                    paint(31., split - 8., title, colors().text);
                                }
                                paint(
                                    split,
                                    if w > 470. { third - 8. } else { w - 36. },
                                    source,
                                    colors().secondary,
                                );
                                if w > 470. {
                                    paint(
                                        third,
                                        w - 34.,
                                        if matches!(e, Entry::Program(..)) {
                                            "VST3"
                                        } else {
                                            kind
                                        },
                                        colors().muted,
                                    );
                                }
                                let starred = browser.history.favorites.contains(&id.value());
                                painter.text(
                                    star.center(),
                                    Align2::CENTER_CENTER,
                                    if starred { "★" } else { icons::STAR },
                                    theme::font_regular(16.),
                                    if starred || pin.hovered() {
                                        colors().accent
                                    } else {
                                        colors().muted
                                    },
                                );
                                pin.on_hover_text("Toggle favorite");
                                r.on_hover_text(format!(
                                    "{title} · {source} · {kind}\nDouble-click to load"
                                ));
                            }
                        });
                });
            if let Some(e) = entries.iter().find(|e| Some(e.id()) == browser.selected) {
                ui.horizontal_wrapped(|ui| {
                    let label = if e.is_fx() {
                        "Add effect"
                    } else if s
                        .selected_track
                        .and_then(|id| s.project.find_track(id))
                        .is_some_and(|t| t.kind == TrackKind::Midi)
                    {
                        "Load on selected MIDI track"
                    } else {
                        "Create MIDI track"
                    };
                    if theme::primary_button(ui, label, 28.).clicked() {
                        load = Some(*e);
                    }
                    if matches!(e, Entry::Synth(_) | Entry::Kit(_) | Entry::Program(..))
                        && ui
                            .add_enabled(
                                !a.recording,
                                egui::Button::new(format!("{}  Preview", icons::PLAY)),
                            )
                            .clicked()
                        && let Some(sound) = e.sound()
                    {
                        actions.push(UiAction::PreviewLibrary(Box::new(sound)));
                    }
                    ui.add(egui::Label::new(e.details().0).truncate());
                    if !s.status_toast.is_empty() {
                        ui.label(theme::text_regular(&s.status_toast, 11., colors().muted));
                    }
                });
            } else {
                ui.label(theme::text_regular(
                    "↑ ↓  Select     Enter  Preview     Double-click to load",
                    11.5,
                    colors().muted,
                ));
            }
        });
    if let Some(entry) = load {
        let id = entry.id().value();
        changed = true;
        browser.history.recent.retain(|item| *item != id);
        browser.history.recent.insert(0, id);
        browser.history.recent.truncate(24);
        browser.last_click = None;
        entry.load(s, actions);
        set_expanded(ui.ctx(), false);
    }
    if changed {
        super::preferences::save_history(ui.ctx(), s, browser.history.clone());
    }
    ui.data_mut(|d| d.insert_temp(key, browser));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prism_uses_current_factory_program_and_keeps_project_intact_until_load() {
        let bank = banks()
            .iter()
            .find(|b| b.source == "Noctave Prism")
            .unwrap();
        let plugin = UiPlugin {
            path: "prism.vst3".into(),
            class_id: bank.class.clone(),
            name: bank.source.clone(),
            vendor: "Noctave".into(),
            is_effect: false,
        };
        let item = Entry::Program(&plugin, bank, 127);
        let mut s = DawUi::new();
        let before = serde_json::to_value(&s.project).unwrap();
        let mut actions = Vec::new();
        assert!(matches!(
            item.sound(),
            Some(Sound::Program { index: 127, .. })
        ));
        item.load(&mut s, &mut actions);
        let [UiAction::AddInstrumentTrack { plugin }] = actions.as_slice() else {
            panic!("missing instrument")
        };
        assert_eq!(plugin.parameters.get(&60), Some(&(127.0 / 255.0)));
        assert_eq!(before, serde_json::to_value(&s.project).unwrap());
    }
}
