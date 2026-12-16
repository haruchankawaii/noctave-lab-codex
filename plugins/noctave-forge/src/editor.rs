use crate::*;
use std::sync::{Arc, atomic::Ordering};
mod hardware;
mod panels;
mod rigs;
mod tools;
use egui::{Color32 as C, *};
use hardware::*;
use panels::*;
use tools::*;
const BG: C = C::from_rgb(23, 25, 30);
const PANEL: C = C::from_rgb(29, 32, 38);
const TEXT: C = C::from_rgb(229, 232, 240);
const MUTED: C = C::from_rgb(159, 166, 183);
const ACC: C = C::from_rgb(174, 175, 255);
const LINE: C = C::from_rgb(52, 55, 66);
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Library {
    favorites: Vec<usize>,
    recent: Vec<usize>,
    saved: std::collections::BTreeMap<usize, Patch>,
    #[serde(default)]
    files: std::collections::BTreeMap<usize, Assets>,
}
#[derive(Default, Clone)]
struct State {
    shelf: rigs::Shelf,
    mapping: bool,
    learning: Option<usize>,
    cc_slot: usize,
    manual: u8,
    page: usize,
    search: String,
    filter: usize,
    genre: usize,
    library: Library,
    undo: Vec<(Patch, Assets)>,
    redo: Vec<(Patch, Assets)>,
    drag: bool,
    message: String,
    notice_until: f64,
    now: f64,
    rig: usize,
    amp: usize,
    amp_tab: usize,
    studio: usize,
    take: usize,
    monitor: Option<Arc<Monitor>>,
    vst: bool,
    request: Option<usize>,
    levels: [f32; 3],
    start: Option<u64>,
    calibration: Option<Calibration>,
    target: Option<(String, Profile)>,
    source: Option<(String, Profile)>,
    task: Option<AnalysisJob>,
    spectra: Vec<f32>,
    drag_slot: Option<usize>,
    visible_preset: Option<usize>,
    rack_memory: [usize; 3],
    mic_left: [bool; 2],
}
impl State {
    fn notify(&mut self, s: impl Into<String>) {
        self.message = s.into();
        self.notice_until = self.now + 4.5
    }
    fn files_available(&self) -> bool {
        !self.vst || self.monitor.is_some()
    }
}
fn path() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Noctave Lab/forge-user-v1.json")
}
fn save(s: &mut State) {
    let file = path();
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec(&s.library)?)?;
        std::fs::rename(tmp, file)
    })();
    s.notify(if result.is_ok() {
        "Saved"
    } else {
        "Save failed"
    });
}
fn row(ui: &mut Ui, name: &str, on: bool) -> Response {
    ui.add(
        Button::new(RichText::new(name).color(if on { ACC } else { TEXT }))
            .fill(if on {
                C::from_rgb(54, 57, 80)
            } else {
                C::TRANSPARENT
            })
            .stroke(Stroke::NONE)
            .min_size(vec2(0., 26.)),
    )
}
fn select(s: &mut State, p: &mut Patch, files: &mut Assets, j: usize) {
    s.shelf.open = false;
    if s.filter == 3 {
        let k = j * 4 + p.ix(1);
        let Some(preset) = s.library.saved.get(&k) else {
            s.notify("No saved version for this scene");
            return;
        };
        *p = *preset;
        *files = s.library.files.get(&k).cloned().unwrap_or_default();
    } else {
        set_parameter(p, 0, PARAMS[0].normalized(j as f32));
    }
    s.library.recent.retain(|i| *i != j);
    s.library.recent.insert(0, j);
    s.library.recent.truncate(32);
    save(s);
    if s.message == "Saved" {
        s.message.clear()
    }
}
fn browser(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State) {
    ui.label(RichText::new("Factory presets").size(16.).strong());
    ui.add_space(3.);
    ui.add(
        TextEdit::singleline(&mut s.search)
            .hint_text("Search presets")
            .desired_width(183.),
    );
    ui.horizontal(|ui| {
        for (i, n) in ["All", "★", "Recent", "Saved"].into_iter().enumerate() {
            if row(ui, n, s.filter == i).clicked() {
                s.filter = i
            }
        }
    });
    ComboBox::from_id_salt("genre")
        .width(181.)
        .selected_text(if s.genre == 0 {
            "All styles"
        } else {
            factory()[(s.genre - 1) * 20].genre
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut s.genre, 0, "All styles");
            for (j, b) in factory().chunks(20).enumerate() {
                ui.selectable_value(&mut s.genre, j + 1, b[0].genre);
            }
        });
    ui.separator();
    let query = s.search.trim().to_lowercase();
    let mut list: Vec<_> = factory()
        .iter()
        .enumerate()
        .filter(|(i, b)| {
            (s.genre == 0 || s.genre == 1 + i / 20)
                && (query.is_empty()
                    || b.name.to_lowercase().contains(&query)
                    || b.genre.to_lowercase().contains(&query))
                && match s.filter {
                    1 => s.library.favorites.contains(i),
                    2 => s.library.recent.contains(i),
                    3 => s.library.saved.contains_key(&(i * 4 + p.ix(1))),
                    _ => true,
                }
        })
        .map(|(i, _)| i)
        .collect();
    if s.filter == 2 {
        list.sort_by_key(|j| s.library.recent.iter().position(|i| i == j));
    }
    ui.colored_label(MUTED, format!("{} presets", list.len()));
    let mut scroll = ScrollArea::vertical()
        .id_salt(("library", &s.search, s.genre, s.filter))
        .max_height(325.);
    if s.visible_preset != Some(p.ix(0)) {
        s.visible_preset = Some(p.ix(0));
        if let Some(index) = list.iter().position(|&x| x == p.ix(0)) {
            scroll = scroll.vertical_scroll_offset(index.saturating_sub(4) as f32 * 33.);
        }
    }
    scroll.show_rows(ui, 28., list.len(), |ui, range| {
        for i in &list[range] {
            let j = *i;
            ui.horizontal(|ui| {
                let (rect, r) = ui.allocate_exact_size(vec2(150., 28.), Sense::click());
                if j == p.ix(0) || r.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        4.,
                        if j == p.ix(0) {
                            C::from_rgb(56, 58, 79)
                        } else {
                            LINE
                        },
                    );
                }
                ui.painter().text(
                    rect.left_center() + vec2(6., 0.),
                    Align2::LEFT_CENTER,
                    factory()[j].name,
                    FontId::proportional(13.),
                    TEXT,
                );
                if r.clicked() {
                    select(s, p, files, j);
                    s.visible_preset = Some(j);
                }
                let starred = s.library.favorites.contains(&j);
                if ui
                    .add(
                        Button::new(
                            RichText::new(if starred { "★" } else { "☆" })
                                .size(19.)
                                .color(if starred { ACC } else { MUTED }),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    if starred {
                        s.library.favorites.retain(|id| *id != j)
                    } else {
                        s.library.favorites.push(j)
                    }
                    save(s)
                }
            });
        }
    });
}

pub struct EditResult {
    pub changed: bool,
    pub audition: Option<usize>,
}
pub fn native_editor(ui: &mut Ui, p: &mut Patch, files: &mut Assets, id: u128) -> EditResult {
    draw(ui, p, files, Some(crate::monitor(id)), false)
}
fn scene(s: &mut State, p: &mut Patch, files: &mut Assets, i: usize) {
    let k = p.ix(0) * 4 + i;
    if let Some(preset) = s.library.saved.get(&k) {
        *p = *preset;
        *files = s.library.files.get(&k).cloned().unwrap_or_default()
    } else {
        set_parameter(p, 1, i as f32 / 3.);
    }
}
fn header(ui: &mut Ui, p: &mut Patch, files: &mut Assets, s: &mut State, history: &mut bool) {
    let g = ui.painter();
    g.rect_filled(rect(ui, 0., 0., 1000., 49.), 0., PANEL);
    for (j, h) in [9., 19., 13., 25., 15., 7.].into_iter().enumerate() {
        let x = 16. + 4. * j as f32;
        g.rect_filled(rect(ui, x, 24. - h * 0.5, 2.5, h), 1., ACC);
    }
    left(ui, 49., 24., "Noctave Forge", 18.8, TEXT);
    rule(ui, 0., 49., 1000.);
    for (i, name) in ["Quick", "Rig", "Amp", "Cab", "Studio", "Match", "Live"]
        .into_iter()
        .enumerate()
    {
        let x = 225. + i as f32 * 77.;
        let r = rect(ui, x, 3., 73., 45.);
        let response = ui
            .interact(r, ui.id().with(("tab", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            s.shelf.open = false;
            s.page = i;
            s.message.clear()
        }
        if s.page == i && !s.shelf.open {
            g.rect_filled(rect(ui, x + 6., 46., 61., 3.), 1., ACC);
        }
        center(
            ui,
            x + 36.5,
            24.,
            name,
            14.,
            if s.page == i {
                ACC
            } else if response.hovered() || response.has_focus() {
                C::WHITE
            } else {
                MUTED
            },
        );
    }
    if button(ui, 796., 11., 50., 26., "Undo", false).clicked()
        && let Some((v, f)) = s.undo.pop()
    {
        s.redo.push((*p, files.clone()));
        *p = v;
        *files = f;
        *history = true;
    }
    if button(ui, 850., 11., 50., 26., "Redo", false).clicked()
        && let Some((v, f)) = s.redo.pop()
    {
        s.undo.push((*p, files.clone()));
        *p = v;
        *files = f;
        *history = true;
    }
    if button(
        ui,
        914.,
        11.,
        71.,
        26.,
        if p.ix(14) == 0 { "Active" } else { "Bypass" },
        p.ix(14) == 0,
    )
    .clicked()
    {
        p.0[14] = 1. - p.0[14]
    }
    let i = p.ix(0);
    if button(ui, 233., 66., 25., 28., "<", false).clicked() {
        select(s, p, files, (i + COUNT - 1) % COUNT)
    }
    if button(ui, 262., 66., 25., 28., ">", false).clicked() {
        select(s, p, files, (i + 1) % COUNT)
    }
    rigs::title(ui, s, p, files);
    left(ui, 701., 80., "SCENE", 10.5, MUTED);
    for i in 0..4 {
        if button(
            ui,
            752. + i as f32 * 40.,
            66.,
            36.,
            28.,
            options(1)[i],
            i == p.ix(1),
        )
        .clicked()
        {
            scene(s, p, files, i)
        }
    }
    if button(ui, 917., 66., 68., 28., "Save", false)
        .on_hover_text("Store the current rig under Saved for this scene")
        .clicked()
    {
        let k = p.ix(0) * 4 + p.ix(1);
        s.library.saved.insert(k, *p);
        if files.empty() {
            s.library.files.remove(&k);
        } else {
            s.library.files.insert(k, files.clone());
        }
        save(s);
    }
}
fn footer(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    rule(ui, 232., 560., 750.);
    if let Some(m) = &s.monitor {
        let mut peak = m.peaks();
        for (val, now) in s.levels.iter_mut().zip(&mut peak) {
            *val = (*val * 0.88).max(*now)
        }
        if s.levels.iter().any(|v| *v > 0.0001) || s.start.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(40));
        }
    }
    for j in 0..3 {
        let x = 234. + j as f32 * 254.;
        let gr = j == 1;
        let db = if gr {
            -analysis::db(1. - s.levels[2])
        } else {
            analysis::db(s.levels[if j == 0 { 0 } else { 1 }])
        };
        let v = if gr { db / 36. } else { (db + 60.) / 60. };
        left(ui, x, 576., ["IN", "GR", "OUT"][j], 10.8, MUTED);
        for k in 0..30 {
            let color = if k as f32 >= 30. * v {
                LINE
            } else if gr {
                GOLD
            } else if k >= 29 {
                C::from_rgb(255, 108, 102)
            } else if k >= 26 {
                GOLD
            } else {
                GREEN
            };
            ui.painter()
                .rect_filled(rect(ui, x + 30. + 5.3 * k as f32, 572., 4., 8.), 1., color);
        }
        let label = if db < -65. {
            "—".into()
        } else if db.abs() < 0.05 {
            "0.0".into()
        } else {
            format!("{db:.1}")
        };
        text(ui, x + 232., 576., Align2::RIGHT_CENTER, &label, 11.4, TEXT);
        ui.interact(
            rect(ui, x, 566., 231., 21.),
            ui.id().with(("meter", j)),
            Sense::hover(),
        )
        .on_hover_text(
            [
                "Raw DI peak in dBFS",
                "Peak reduction from the gate or output safety limiter, in dB",
                "Output peak in dBFS",
            ][j],
        );
    }
    for (x, i) in [(234., 10), (357., 11), (478., 12), (619., 91), (738., 9)] {
        let w = if i == 12 {
            60.
        } else if i == 9 {
            55.
        } else {
            43.
        };
        left(ui, x, 607., PARAMS[i].name, 12.2, MUTED);
        readout(ui, p, i, x + w + 35., 597., 70.);
    }
    choose(ui, p, 13, 873., 594., 109.);
}
fn audition(ui: &mut Ui, s: &mut State) {
    rule(ui, 14., 547., 186.);
    left(ui, 15., 564., "GUITAR DI", 10.5, MUTED);
    let m = s.monitor.clone();
    let playing = s.vst
        && m.as_ref()
            .is_some_and(|m| m.audition.load(Ordering::Acquire) > 0);
    let mut pick = child(ui, 14., 581., 99., 27.);
    pick.spacing_mut().combo_width = 100.;
    pick.spacing_mut().interact_size.y = 26.;
    ComboBox::from_id_salt("take")
        .width(100.)
        .selected_text(TAKES[s.take])
        .show_ui(&mut pick, |ui| {
            for (i, n) in TAKES.iter().enumerate() {
                ui.selectable_value(&mut s.take, i, *n);
            }
        });
    if button(
        ui,
        119.,
        581.,
        81.,
        26.,
        if playing { "Stop" } else { "Audition" },
        playing,
    )
    .on_hover_text("Preview a clean electric guitar through this rig · Stop transport first")
    .clicked()
    {
        if s.vst {
            if let Some(mon) = m {
                mon.audition.store(
                    if playing { 0 } else { 257 + s.take as u32 },
                    Ordering::Release,
                );
                if !playing {
                    s.notify("Audition requires active audio with transport stopped")
                }
            } else {
                s.notify("The host did not connect this editor to the processor")
            }
        } else {
            s.request = Some(s.take);
            s.notify("Preparing guitar preview")
        }
    }
}
pub(crate) fn draw(
    ui: &mut Ui,
    p: &mut Patch,
    files: &mut Assets,
    mon: Option<Arc<Monitor>>,
    vst: bool,
) -> EditResult {
    let key = ui.id().with("forge-11");
    let before = (*p, files.clone());
    let mut s = ui
        .data_mut(|d| d.remove_temp::<State>(key))
        .unwrap_or_else(|| State {
            library: std::fs::read(path())
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default(),
            ..Default::default()
        });
    s.vst = vst;
    s.monitor = mon;
    s.now = ui.input(|i| i.time);
    let mut history = false;
    ui.allocate_ui_with_layout(vec2(1000., 636.), Layout::top_down(Align::Min), |root| {
        let mut base = root.new_child(
            UiBuilder::new()
                .id_salt("forge-frame")
                .max_rect(Rect::from_min_size(root.cursor().min, vec2(1000., 636.))),
        );
        let ui = &mut base;
        ui.set_min_size(vec2(1000., 636.));
        let v = ui.visuals_mut();
        *v = Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = LINE;
        v.widgets.inactive.bg_fill = LINE;
        v.widgets.inactive.weak_bg_fill = C::from_rgb(43, 46, 55);
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.extreme_bg_color = BLACK;
        ui.spacing_mut().item_spacing = vec2(6., 5.);
        ui.spacing_mut().interact_size.y = 23.;
        ui.spacing_mut().scroll.floating = false;
        ui.painter()
            .rect_filled(rect(ui, 0., 0., 1000., 636.), 0., BG);
        ui.painter()
            .rect_filled(rect(ui, 0., 49., 216., 587.), 0., PANEL);
        ui.painter().vline(
            ui.max_rect().left() + 216.,
            rect(ui, 0., 49., 1., 587.).y_range(),
            Stroke::new(1f32, LINE),
        );
        header(ui, p, files, &mut s, &mut history);
        let mut side = child(ui, 14., 64., 188., 475.);
        side.set_clip_rect(side.clip_rect().intersect(rect(ui, 8., 53., 203., 491.)));
        browser(&mut side, p, files, &mut s);
        audition(ui, &mut s);
        let mut area = child(ui, 233., 112., 750., 438.);
        service(&mut s, p);
        if s.learning.is_some() && (s.page != 6 || s.shelf.open || !s.mapping || p.ix(MIDI) == 0) {
            if let Some(m) = &s.monitor {
                m.cancel_cc()
            }
            s.learning = None;
        }
        if s.shelf.open {
            rigs::draw_rigs(&mut area, p, files, &mut s)
        } else {
            match s.page {
                0 => quick(&mut area, p, files, &mut s),
                1 => rig(&mut area, p, &mut s),
                2 => amp(&mut area, p, files, &mut s),
                3 => cab(&mut area, p, files, &mut s),
                4 => studio(&mut area, p, &mut s),
                5 => matching(&mut area, p, files, &mut s),
                _ => live(&mut area, p, files, &mut s),
            }
        }
        footer(ui, p, &mut s);
        if !s.message.is_empty() && s.now < s.notice_until {
            let text = s.message.chars().take(85).collect::<String>();
            // Notices replace the preset title temporarily. Never obscure
            // knobs, readouts or footswitches in the bottom rack.
            let r = rect(ui, 294., 56., 250., 49.);
            let g = ui
                .ctx()
                .layer_painter(LayerId::new(Order::Tooltip, ui.id().with("notice")));
            g.rect(
                r,
                6.,
                C::from_rgb(42, 45, 61),
                Stroke::new(1f32, ACC),
                StrokeKind::Inside,
            );
            let galley = g.layout(text, FontId::proportional(12.5), TEXT, r.width() - 16.);
            g.with_clip_rect(r)
                .galley(r.center() - galley.size() * 0.5, galley, TEXT);
        }
        root.allocate_space(vec2(1000., 636.));
    });
    let changed = before.0 != *p || before.1 != *files;
    if changed && !history {
        if !s.drag {
            s.undo.push(before);
            if s.undo.len() > 40 {
                s.undo.remove(0);
            }
            s.redo.clear();
        }
        s.drag = true;
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        s.drag = false
    }
    let audition = s.request.take();
    ui.data_mut(|d| d.insert_temp(key, s));
    EditResult { changed, audition }
}
