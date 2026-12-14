use crate::{PARAMS, Patch, factory, options, set_parameter};
use egui::{Color32 as C, *};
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
}
#[derive(Default, Clone)]
struct State {
    page: usize,
    search: String,
    filter: usize,
    genre: usize,
    library: Library,
    hero: Option<TextureHandle>,
    undo: Vec<Patch>,
    redo: Vec<Patch>,
    drag: Option<Patch>,
    message: String,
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
    s.message = if result.is_ok() {
        "Saved".into()
    } else {
        "Save failed".into()
    };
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
fn knob(ui: &mut Ui, p: &mut Patch, i: usize, d: f32, metal: bool) {
    let par = &PARAMS[i];
    let (r, res) = ui.allocate_exact_size(vec2(d, d), Sense::click_and_drag());
    let c = r.center();
    if res.dragged() {
        let delta = ui.input(|i| i.pointer.delta());
        let k = if ui.input(|i| i.modifiers.shift) {
            0.0009
        } else {
            0.006
        };
        p.0[i] = (p.0[i] + (delta.x - delta.y) * k).clamp(0., 1.)
    }
    if res.double_clicked() {
        p.0[i] = factory()[p.ix(0)].patch.0[i]
    }
    let point = |v: f32| Vec2::angled(2.26 + 4.90 * v);
    let painter = ui.painter();
    let a = d * 0.46;
    painter.circle_filled(c + vec2(0., 2.), a, C::from_black_alpha(160));
    painter.circle(
        c,
        a - 1.,
        if metal {
            C::from_gray(33)
        } else {
            C::from_rgb(41, 43, 49)
        },
        Stroke::new(1f32, C::from_gray(84)),
    );
    let v = p.0[i];
    if !metal {
        painter.add(Shape::line(
            (0..=40)
                .map(|k| c + point(v * k as f32 / 40.) * a)
                .collect(),
            Stroke::new(3f32, if res.hovered() { C::WHITE } else { ACC }),
        ));
    }
    painter.line_segment(
        [c + point(v) * a * 0.48, c + point(v) * a * 0.86],
        Stroke::new(2f32, C::WHITE),
    );
    res.on_hover_text(format!(
        "{}  {}\nShift for precision · Double-click to reset",
        par.name,
        par.display(v)
    ));
}
fn value(ui: &mut Ui, p: &mut Patch, i: usize) {
    let par = &PARAMS[i];
    let mut val = p.v(i);
    let r = ui.add(
        DragValue::new(&mut val)
            .range(par.min..=par.max)
            .speed((par.max - par.min) / 400.)
            .fixed_decimals(if par.discrete { 0 } else { 1 })
            .suffix(par.unit),
    );
    if r.changed() {
        p.put(i, if par.discrete { val.round() } else { val })
    }
}
fn field(ui: &mut Ui, p: &mut Patch, i: usize) {
    let par = &PARAMS[i];
    ui.push_id(i, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized([98., 22.], Label::new(par.name));
            let opts = options(i);
            if !opts.is_empty() {
                ComboBox::from_id_salt(i)
                    .width(152.)
                    .selected_text(par.display(p.0[i]))
                    .show_ui(ui, |ui| {
                        for (j, name) in opts.iter().enumerate() {
                            if ui.selectable_label(p.ix(i) == j, *name).clicked() {
                                p.put(i, j as f32)
                            }
                        }
                    });
            } else {
                let mut a = p.v(i);
                if ui
                    .add(if par.discrete {
                        Slider::new(&mut a, par.min..=par.max)
                            .integer()
                            .show_value(false)
                    } else {
                        Slider::new(&mut a, par.min..=par.max).show_value(false)
                    })
                    .changed()
                {
                    p.put(i, a)
                }
                value(ui, p, i)
            }
        });
    });
}
fn group(ui: &mut Ui, p: &mut Patch, title: &str, ids: &[usize]) {
    ui.add_space(9.);
    ui.colored_label(ACC, RichText::new(title).strong());
    ui.separator();
    for pair in ids.chunks(2) {
        ui.columns(2, |cols| {
            for (col, i) in cols.iter_mut().zip(pair) {
                field(col, p, *i)
            }
        });
    }
}
fn select(s: &mut State, p: &mut Patch, j: usize) {
    if s.filter == 3 {
        if let Some(v) = s.library.saved.get(&j) {
            *p = *v
        }
    } else {
        set_parameter(p, 0, PARAMS[0].normalized(j as f32));
    }
    s.library.recent.retain(|i| *i != j);
    s.library.recent.insert(0, j);
    s.library.recent.truncate(32);
    save(s);
    s.message.clear();
}
fn browser(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    ui.heading("Presets");
    ui.add_space(6.);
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
    ScrollArea::vertical()
        .id_salt(("library", &s.search, s.genre, s.filter))
        .max_height(403.)
        .show_rows(ui, 28., list.len(), |ui, range| {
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
                        select(s, p, if s.filter == 3 { 4 * j + p.ix(1) } else { j })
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
fn quick(ui: &mut Ui, p: &mut Patch, s: &mut State) {
    let (r, _) = ui.allocate_exact_size(vec2(740., 243.), Sense::hover());
    let image = s.hero.get_or_insert_with(|| {
        let im = image::load_from_memory(include_bytes!("../head.png"))
            .unwrap()
            .resize(1480, 490, image::imageops::FilterType::Triangle)
            .to_rgba8();
        ui.ctx().load_texture(
            "forge-head",
            ColorImage::from_rgba_unmultiplied(
                [im.width() as usize, im.height() as usize],
                im.as_raw(),
            ),
            TextureOptions::LINEAR,
        )
    });
    ui.painter().image(
        image.id(),
        r,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        C::WHITE,
    );
    for (j, i) in [2, 28, 29, 30, 31, 32].into_iter().enumerate() {
        let center = r.min + vec2(151. + j as f32 * 95., 180.);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("head", i))
                .max_rect(Rect::from_center_size(center, vec2(33., 33.))),
        );
        knob(&mut child, p, i, 33., true);
        ui.painter().text(
            center + vec2(0., 22.),
            Align2::CENTER_CENTER,
            PARAMS[i].name.to_uppercase(),
            FontId::proportional(10.),
            C::WHITE,
        );
    }
    ui.add_space(17.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        for i in 2..10 {
            ui.allocate_ui_with_layout(vec2(87., 111.), Layout::top_down(Align::Center), |ui| {
                ui.label(PARAMS[i].name);
                knob(ui, p, i, 63., false);
                value(ui, p, i);
            });
        }
    });
    ui.add_space(12.);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        for (j, i) in [57, 15, 20, 66, 69, 73].into_iter().enumerate() {
            if j > 0 {
                ui.colored_label(MUTED, "—");
            }
            if row(ui, &PARAMS[i].display(p.0[i]), false).clicked() {
                s.page = [1, 2, 3, 4, 4, 4][j]
            }
        }
    });
}
fn details(ui: &mut Ui, p: &mut Patch, page: usize) {
    ScrollArea::vertical()
        .id_salt(("forge", page))
        .max_height(430.)
        .show(ui, |ui| match page {
            1 => {
                ui.colored_label(ACC, "Pedalboard    /    Drag to swap slots");
                ui.horizontal(|ui| {
                    for i in 0..4 {
                        let (r, payload) = ui.dnd_drop_zone::<usize, _>(
                            Frame::new().fill(PANEL).inner_margin(5.),
                            |ui| {
                                ui.dnd_drag_source(Id::new((ui.id(), "slot", i)), i, |ui| {
                                    ui.set_width(162.);
                                    ui.label(format!(
                                        "{}   {}",
                                        i + 1,
                                        PARAMS[57 + i].display(p.0[57 + i])
                                    ));
                                });
                            },
                        );
                        if let Some(from) = payload {
                            if *from < 4 {
                                p.0.swap(57 + *from, 57 + i);
                                p.0.swap(61 + *from, 61 + i)
                            }
                        }
                        r.response.on_hover_text("Drag to reorder");
                    }
                });
                group(
                    ui,
                    p,
                    "Chain   /   Use Pre slots to set how many pedals play before the amplifier",
                    &[57, 61, 58, 62, 59, 63, 60, 64, 65, 93, 94, 95, 96, 41],
                );
                group(ui, p, "Input and gate", &[10, 11, 12, 97, 81, 82, 91, 92]);
            }
            2 => {
                group(
                    ui,
                    p,
                    "Dual amplifier   /   Blend at 0% isolates A",
                    &[15, 16, 2, 85, 18, 19, 17, 83, 98, 41],
                );
                group(ui, p, "Tone stack", &[28, 29, 30, 31, 32, 33, 39, 40]);
                group(ui, p, "Power section", &[38, 34, 35, 36, 37, 6]);
            }
            3 => {
                group(ui, p, "Cabinets and microphone colour", &[20, 21, 22, 23]);
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    for j in 0..2 {
                        let (r, res) =
                            ui.allocate_exact_size(vec2(340., 151.), Sense::click_and_drag());
                        let c = r.center();
                        let g = ui.painter();
                        g.rect_filled(r, 6., PANEL);
                        for (i, radius) in [69., 63., 59., 55., 51., 47., 43., 39., 35., 30., 21.]
                            .into_iter()
                            .enumerate()
                        {
                            g.circle(
                                c,
                                radius,
                                C::from_gray(31 + i as u8),
                                Stroke::new(1f32, LINE),
                            );
                        }
                        if (res.dragged() || res.clicked())
                            && let Some(x) = res.interact_pointer_pos()
                        {
                            p.0[24 + j] = ((x.x - c.x).abs() / 64.).min(1.);
                            p.0[26 + j] = ((x.y - r.top()) / r.height()).clamp(0., 1.)
                        }
                        g.circle_filled(
                            pos2(c.x + p.0[24 + j] * 64., r.top() + p.0[26 + j] * r.height()),
                            6.,
                            ACC,
                        );
                        g.text(
                            r.min + vec2(12., 10.),
                            Align2::LEFT_TOP,
                            if j == 0 { "A" } else { "B" },
                            FontId::proportional(15.),
                            ACC,
                        );
                    }
                });
                group(
                    ui,
                    p,
                    "Drag each marker to set position and distance",
                    &[24, 25, 26, 27, 86, 87, 88, 84, 17, 83],
                );
            }
            _ => {
                group(
                    ui,
                    p,
                    "Guitar Enhance",
                    &[
                        42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 4,
                    ],
                );
                group(
                    ui,
                    p,
                    "Movement and echo",
                    &[66, 68, 67, 69, 70, 71, 72, 89, 90, 7],
                );
                group(
                    ui,
                    p,
                    "Space and finish",
                    &[73, 76, 74, 75, 77, 78, 79, 80, 8, 9],
                );
            }
        });
}
pub fn editor(ui: &mut Ui, p: &mut Patch) -> bool {
    let key = ui.id().with("forge");
    let before = *p;
    let mut s = ui
        .data_mut(|d| d.remove_temp::<State>(key))
        .unwrap_or_else(|| State {
            library: std::fs::read(path())
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default(),
            ..Default::default()
        });
    let mut history = false;
    ui.scope(|ui| {
        ui.set_min_size(vec2(1000., 636.));
        ui.set_max_width(1000.);
        let v = ui.visuals_mut();
        *v = Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = LINE;
        v.widgets.inactive.bg_fill = LINE;
        v.widgets.inactive.weak_bg_fill = LINE;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        ui.spacing_mut().item_spacing = vec2(6., 5.);
        ui.spacing_mut().interact_size.y = 23.;
        ui.spacing_mut().slider_width = 108.;
        ui.spacing_mut().scroll.floating = false;
        let origin = ui.cursor().min;
        let bg = Rect::from_min_size(origin, vec2(1000., 636.));
        ui.painter().rect_filled(bg, 0., BG);
        let area = |x, y, w, h| {
            UiBuilder::new().max_rect(Rect::from_min_size(origin + vec2(x, y), vec2(w, h)))
        };
        ui.scope_builder(area(16., 12., 970., 38.), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Noctave Forge").size(22.).strong());
                ui.add_space(133.);
                for (i, tab) in ["Quick", "Rig", "Amp", "Cab", "Studio"]
                    .into_iter()
                    .enumerate()
                {
                    if row(ui, tab, i == s.page).clicked() {
                        s.page = i
                    }
                    ui.add_space(15.);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if row(
                        ui,
                        if p.ix(14) == 0 { "Active" } else { "Bypass" },
                        p.ix(14) == 0,
                    )
                    .clicked()
                    {
                        p.0[14] = 1. - p.0[14]
                    }
                    if ui.small_button("Redo").clicked()
                        && let Some(v) = s.redo.pop()
                    {
                        s.undo.push(*p);
                        *p = v;
                        history = true
                    }
                    if ui.small_button("Undo").clicked()
                        && let Some(v) = s.undo.pop()
                    {
                        s.redo.push(*p);
                        *p = v;
                        history = true
                    }
                });
            });
        });
        ui.painter().rect_filled(
            Rect::from_min_size(origin + vec2(0., 52.), vec2(218., 584.)),
            0.,
            PANEL,
        );
        ui.scope_builder(area(14., 66., 188., 560.), |ui| browser(ui, p, &mut s));
        ui.scope_builder(area(238., 60., 744., 66.), |ui| {
            let preset = &factory()[p.ix(0)];
            ui.colored_label(MUTED, preset.genre.to_uppercase());
            ui.horizontal(|ui| {
                if ui.small_button("<").clicked() {
                    select(&mut s, p, (p.ix(0) + 479) % 480)
                }
                ui.label(RichText::new(preset.name).size(23.).strong());
                if ui.small_button(">").clicked() {
                    select(&mut s, p, (p.ix(0) + 1) % 480)
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("Save")
                        .on_hover_text("Save this preset and scene under Saved")
                        .clicked()
                    {
                        s.library.saved.insert(p.ix(0) * 4 + p.ix(1), *p);
                        save(&mut s)
                    }
                    for i in (0..4).rev() {
                        if row(ui, options(1)[i], p.ix(1) == i).clicked() {
                            let j = p.ix(0) * 4 + i;
                            if let Some(v) = s.library.saved.get(&j) {
                                *p = *v
                            } else {
                                set_parameter(p, 1, i as f32 / 3.);
                            }
                        }
                    }
                    ui.colored_label(MUTED, &s.message);
                });
            });
        });
        ui.scope_builder(area(238., 128., 744., 436.), |ui| {
            if s.page == 0 {
                quick(ui, p, &mut s)
            } else {
                details(ui, p, s.page)
            }
        });
        ui.scope_builder(area(238., 580., 744., 49.), |ui| {
            ui.separator();
            ui.horizontal(|ui| {
                for i in [10, 11, 12, 91] {
                    ui.label(PARAMS[i].name);
                    value(ui, p, i);
                    ui.add_space(7.);
                }
                ComboBox::from_id_salt("quality")
                    .width(117.)
                    .selected_text(PARAMS[13].display(p.0[13]))
                    .show_ui(ui, |ui| {
                        for (i, n) in options(13).iter().enumerate() {
                            if ui.selectable_label(p.ix(13) == i, *n).clicked() {
                                p.put(13, i as f32)
                            }
                        }
                    });
            });
        });
    });
    if before != *p && !history {
        if s.drag.is_none() {
            s.undo.push(before);
            if s.undo.len() > 40 {
                s.undo.remove(0);
            }
            s.redo.clear();
        }
        s.drag = Some(before)
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        s.drag = None
    }
    ui.data_mut(|d| d.insert_temp(key, s));
    before != *p
}
