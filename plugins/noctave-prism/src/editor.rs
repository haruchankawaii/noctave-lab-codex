//! Noctave Prism's Win32 editor is rendered locally. It holds no processor
//! pointers: parameter edits go back through the ordinary VST controller.
use crate::{
    favorites::Favorites,
    params::{EDITIONS, P, PARAMS, Patch, ROUTES, Scale},
    presets::{self, CATEGORIES, factory},
    synth,
    vst::NAME,
};
use egui::{self as e, Align2, Color32 as C, Pos2, Rect, Shape, Stroke, Ui, pos2 as pt, vec2 as v};
use std::f32::consts::{PI, TAU};
mod browser;
mod panels;
const BG: C = C::from_rgb(16, 17, 22);
const PANEL: C = C::from_rgb(30, 32, 40);
const WELL: C = C::from_rgb(19, 21, 28);
const EDGE: C = C::from_rgb(49, 52, 63);
const TEXT: C = C::from_rgb(238, 240, 249);
const DIM: C = C::from_rgb(164, 171, 191);
const INK: C = C::from_rgb(118, 128, 151);
const VIOLET: C = C::from_rgb(175, 160, 255);
const MINT: C = C::from_rgb(102, 221, 203);
const SKY: C = C::from_rgb(108, 183, 255);
const PEACH: C = C::from_rgb(255, 182, 122);
const ACCENTS: [C; 3] = [VIOLET, MINT, PEACH];

pub fn style(ctx: &e::Context) {
    ctx.style_mut(|s| {
        s.animation_time = 0.;
        s.visuals = e::Visuals::dark();
        s.visuals.selection.bg_fill = VIOLET.gamma_multiply(0.35);
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.extreme_bg_color = WELL;
        s.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, VIOLET);
        s.visuals.window_fill = PANEL;
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, EDGE);
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, EDGE);
        s.visuals.widgets.open.bg_fill = PANEL;
        s.visuals.widgets.hovered.weak_bg_fill = EDGE;
    });
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pt(x, y), v(w, h))
}
fn tint(c: C, a: f32) -> C {
    c.gamma_multiply(a)
}
fn fill(ui: &Ui, r: Rect, radius: u8, c: C) {
    ui.painter().rect_filled(r, radius, c);
}
fn outline(ui: &Ui, r: Rect, radius: u8, c: C) {
    ui.painter()
        .rect_stroke(r, radius, Stroke::new(1.0_f32, c), e::StrokeKind::Inside);
}
fn line(ui: &Ui, a: Pos2, b: Pos2, width: f32, c: C) {
    ui.painter().line_segment([a, b], Stroke::new(width, c));
}
fn path(ui: &Ui, points: Vec<Pos2>, width: f32, c: C) {
    ui.painter().add(Shape::line(points, Stroke::new(width, c)));
}
fn label(ui: &Ui, x: f32, y: f32, s: impl ToString, size: f32, c: C) {
    ui.painter().text(
        pt(x, y),
        Align2::LEFT_CENTER,
        s.to_string(),
        e::FontId::proportional(size),
        c,
    );
}
fn center(ui: &Ui, x: f32, y: f32, s: impl ToString, size: f32, c: C) {
    ui.painter().text(
        pt(x, y),
        Align2::CENTER_CENTER,
        s.to_string(),
        e::FontId::proportional(size),
        c,
    );
}
fn box_at(ui: &Ui, r: Rect) {
    fill(ui, r, 7, PANEL);
    outline(ui, r, 7, EDGE);
    line(
        ui,
        r.left_top() + v(7., 1.),
        r.right_top() - v(7., -1.),
        1.,
        C::from_white_alpha(6),
    );
}
fn title(ui: &Ui, x: f32, y: f32, title: &str, c: C) {
    fill(ui, rect(x, y - 5., 3., 11.), 1, c);
    label(ui, x + 11., y, title, 13., TEXT);
}
fn pill(ui: &Ui, r: Rect, s: &str, selected: bool) -> bool {
    let resp = ui.interact(
        r,
        ui.id().with(("tab", r.left() as i32, r.top() as i32, s)),
        e::Sense::click(),
    );
    if selected || resp.hovered() {
        fill(ui, r, 5, if selected { tint(VIOLET, 0.17) } else { EDGE });
    }
    center(
        ui,
        r.center().x,
        r.center().y,
        s,
        12.,
        if selected {
            VIOLET
        } else if resp.hovered() {
            TEXT
        } else {
            DIM
        },
    );
    resp.clicked()
}
fn arrow(ui: &Ui, o: Pos2, d: f32, c: C) {
    path(
        ui,
        vec![o + v(-d * 2., -4.), o + v(d * 2., 0.), o + v(-d * 2., 4.)],
        1.6,
        c,
    )
}
fn param_text(p: Patch, id: P) -> String {
    let val = p.get(id);
    let spec = &PARAMS[id as usize];
    if spec.steps() > 0 {
        return spec.display(p.unit(id));
    }
    if spec.unit == "Hz" && val >= 1000. {
        return format!("{:.2} kHz", val * 0.001);
    }
    if spec.unit == "ms" && val >= 1000. {
        return format!("{:.2} s", val * 0.001);
    }
    if val.abs() >= 100. || (spec.unit == "%" && val.abs() >= 2.) {
        format!("{val:.0} {}", spec.unit)
    } else {
        spec.display(p.unit(id))
    }
}
fn dial(ui: &Ui, o: Pos2, r: f32, n: f32, zero: f32, c: C, hot: bool) {
    let at = |t: f32| {
        let a = (0.75 + 1.50 * t) * PI;
        v(a.cos(), a.sin())
    };
    let arc = |a: f32, b: f32, color: C| {
        if (b - a).abs() < 0.002 {
            return;
        }
        let count = (((a - b).abs() * 50.) as usize).max(3);
        path(
            ui,
            (0..=count)
                .map(|k| o + at(a + (b - a) * k as f32 / count as f32) * r)
                .collect(),
            2.5,
            color,
        );
    };
    arc(0., 1., C::from_rgb(66, 70, 84));
    arc(zero, n, c);
    let painter = ui.painter();
    painter.circle_filled(o + v(0., 1.6), r - 2., BG);
    painter.circle_filled(
        o,
        r - 3.,
        if hot {
            C::from_rgb(71, 75, 90)
        } else {
            C::from_rgb(49, 53, 64)
        },
    );
    painter.circle_stroke(o, r - 3.4, Stroke::new(1.0_f32, C::from_white_alpha(24)));
    line(ui, o + at(n) * r * 0.26, o + at(n) * (r - 5.), 1.9, TEXT);
}
fn star(ui: &Ui, o: Pos2, r: f32, active: bool) {
    let mut points = Vec::new();
    for j in 0..=10 {
        let a = TAU * j as f32 / 10. - PI / 2.;
        points.push(o + v(a.cos(), a.sin()) * (r * if j % 2 == 0 { 1. } else { 0.52 }));
    }
    if active {
        for pair in points.windows(2) {
            ui.painter().add(Shape::convex_polygon(
                vec![o, pair[0], pair[1]],
                PEACH,
                Stroke::NONE,
            ));
        }
    }
    path(ui, points, 1.35, if active { PEACH } else { DIM });
}
#[derive(Default)]
struct Browser {
    search: String,
    filter: usize,
    offset: usize,
    stars: bool,
    reveal: bool,
    focus: bool,
}
struct Entry {
    id: P,
    text: String,
    fresh: bool,
    invalid: bool,
}
pub struct Panel {
    tab: usize,
    last_tab: usize,
    favorites: Favorites,
    failed: bool,
    browser: Browser,
    entry: Option<Entry>,
    saved: [f32; 3],
    drag: Option<(P, f32)>,
    hint: String,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            tab: 0,
            last_tab: 0,
            favorites: Favorites::new(NAME),
            failed: false,
            browser: Browser::default(),
            entry: None,
            saved: [0.75, 0.5, 0.5],
            drag: None,
            hint: String::new(),
        }
    }
}
impl Panel {
    pub fn refresh(&mut self) -> bool {
        self.favorites.refresh()
    }
    fn select(&mut self, p: &mut Patch, id: P, value: usize) {
        self.entry = None;
        let n = PARAMS[id as usize].normalized(value as f32);
        presets::set_parameter(p, id as usize, n);
    }
    fn favorite(&mut self, ui: &Ui, index: usize, o: Pos2) {
        let r = Rect::from_center_size(o, v(29., 29.));
        let response = ui.interact(
            r,
            ui.id().with(("star", o.x as i32, o.y as i32)),
            e::Sense::click(),
        );
        if response.hovered() {
            fill(ui, r, 5, EDGE);
        }
        if response.clicked() {
            self.failed = self.favorites.toggle(index).is_err();
        }
        star(ui, o, 8.5, self.favorites.contains(index));
    }
    fn page(&mut self, tab: usize) {
        self.entry = None;
        self.browser.reveal = tab == 5;
        if tab != 5 {
            self.last_tab = tab;
            self.browser.focus = false;
        }
        self.tab = tab;
    }
    pub fn draw(&mut self, ui: &mut Ui, p: &mut Patch) {
        self.hint.clear();
        fill(ui, rect(0., 0., 1080., 664.), 0, BG);
        self.header(ui, p);
        match self.tab {
            0 => self.synth(ui, p),
            1 => self.voice(ui, p),
            2 => self.motion(ui, p),
            3 => self.matrix(ui, p),
            4 => self.effects(ui, p),
            _ => self.library(ui, p),
        };
        self.strip(ui, p);
        if self.entry.is_some() && ui.input(|i| i.key_pressed(e::Key::Escape)) {
            self.entry = None;
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None
        }
    }

    fn header(&mut self, ui: &mut Ui, p: &mut Patch) {
        fill(ui, rect(0., 0., 1080., 62.), 0, C::from_rgb(26, 27, 35));
        // A prism cut from three interlocking line segments.
        for (i, c) in [VIOLET, SKY, MINT].iter().enumerate() {
            let o = pt(35., 32.);
            let a = i as f32 * TAU / 3.;
            let rot = |x: f32, y: f32| o + v(x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
            path(
                ui,
                vec![rot(-16., 11.), rot(0., -17.), rot(9., -1.5)],
                2.7,
                *c,
            );
            line(ui, rot(-8., 6.), rot(0., -7.), 1.2, *c);
        }
        label(ui, 65., 19., "N O C T A V E", 9.5, DIM);
        label(ui, 64., 38., "P R I S M", 18., TEXT);
        label(ui, 150., 37., "2", 18., VIOLET);
        let id = p.get(P::Preset) as usize;
        let sound = &factory()[id];
        let r = rect(191., 11., 405., 40.);
        fill(ui, r, 6, WELL);
        outline(ui, r, 6, EDGE);
        for (x, dir) in [(208., -1.), (578., 1.)] {
            let hover = ui.interact(
                rect(x - 15., 12., 30., 38.),
                ui.id().with(x as i32),
                e::Sense::click(),
            );
            arrow(
                ui,
                pt(x, 31.),
                dir,
                if hover.hovered() { VIOLET } else { DIM },
            );
            if hover.clicked() {
                self.select(
                    p,
                    P::Preset,
                    (id as isize + dir as isize).rem_euclid(factory().len() as isize) as usize,
                );
            }
        }
        let browse = ui.interact(
            rect(225., 12., 300., 38.),
            ui.id().with("open_library"),
            e::Sense::click(),
        );
        if browse.hovered() {
            fill(ui, browse.rect, 4, EDGE);
        }
        for j in 0..3 {
            line(
                ui,
                pt(236., 27. + 4. * j as f32),
                pt(248., 27. + 4. * j as f32),
                1.4,
                DIM,
            );
        }
        label(ui, 261., 31., sound.name, 15., TEXT);
        ui.painter().text(
            pt(515., 31.),
            Align2::RIGHT_CENTER,
            CATEGORIES[sound.category],
            e::FontId::proportional(12.),
            DIM,
        );
        self.favorite(ui, id, pt(542., 31.));
        if browse.clicked() {
            self.page(if self.tab == 5 { self.last_tab } else { 5 })
        }
        fill(ui, rect(614., 15., 268., 32.), 6, WELL);
        for (i, s) in EDITIONS.iter().enumerate() {
            if pill(
                ui,
                rect(616. + i as f32 * 66., 17., 66., 28.),
                s,
                p.get(P::Edition) as usize == i,
            ) {
                self.select(p, P::Edition, i)
            }
        }
        line(ui, pt(905., 15.), pt(905., 47.), 1., EDGE);
        self.compact(ui, p, P::Output, pt(942., 31.), "Output", VIOLET);
        fill(ui, rect(0., 62., 1080., 38.), 0, C::from_rgb(22, 23, 30));
        line(ui, pt(0., 99.), pt(1080., 99.), 1., EDGE);
        for (i, (x, w, s)) in [
            (12., 109., "Oscillators"),
            (121., 87., "Voice"),
            (208., 92., "Motion"),
            (300., 87., "Matrix"),
            (387., 89., "Effects"),
            (476., 96., "Presets"),
        ]
        .iter()
        .copied()
        .enumerate()
        {
            let r = rect(x, 62., w, 37.);
            let resp = ui.interact(r, ui.id().with(("nav", i)), e::Sense::click());
            if resp.clicked() {
                self.page(i)
            }
            if self.tab == i {
                fill(ui, rect(x + 7., 97., w - 14., 2.), 1, VIOLET);
            }
            center(
                ui,
                x + w * 0.5,
                80.,
                s,
                13.,
                if self.tab == i {
                    VIOLET
                } else if resp.hovered() {
                    TEXT
                } else {
                    DIM
                },
            );
        }
        let message = if self.failed {
            "Could not save favorites"
        } else if self.entry.is_some() {
            "Enter to apply     /     Esc to cancel"
        } else {
            "Shift + drag to fine-tune      /      Click a value to type"
        };
        ui.painter().text(
            pt(1062., 80.),
            Align2::RIGHT_CENTER,
            message,
            e::FontId::proportional(11.5),
            if self.failed { PEACH } else { INK },
        );
    }
    fn strip(&mut self, ui: &mut Ui, p: &mut Patch) {
        fill(ui, rect(0., 612., 1080., 52.), 0, PANEL);
        line(ui, pt(0., 612.), pt(1080., 612.), 1., EDGE);
        label(ui, 20., 638., "MACROS", 11., DIM);
        for (i, id) in [P::Macro1, P::Macro2, P::Macro3, P::Macro4]
            .iter()
            .copied()
            .enumerate()
        {
            let name = match i {
                0 if p.get(P::Src3) == 6. && p.get(P::Dst3) == 0. => "Tone",
                1 if p.get(P::Src6) == 7. && p.get(P::Dst6) == 1. => "Shape",
                2 if p.get(P::Src7) == 8. && p.get(P::Dst7) == 8. => "Layer trim",
                3 if p.get(P::Src8) == 9. && p.get(P::Dst8) == 10. => "Resonance",
                _ => ["Macro 1", "Macro 2", "Macro 3", "Macro 4"][i],
            };
            self.compact(
                ui,
                p,
                id,
                pt(111. + i as f32 * 137., 638.),
                name,
                [VIOLET, MINT, PEACH, SKY][i],
            );
        }
        line(ui, pt(646., 622.), pt(646., 654.), 1., EDGE);
        if !self.hint.is_empty() {
            label(ui, 672., 638., &self.hint, 12., TEXT);
        } else {
            label(ui, 672., 638., "MOD WHEEL", 10.5, DIM);
            fill(ui, rect(757., 636., 92., 4.), 2, EDGE);
            fill(ui, rect(757., 636., 92. * p.unit(P::Wheel), 4.), 2, MINT);
            label(ui, 877., 638., "BEND", 10.5, DIM);
            center(
                ui,
                947.,
                638.,
                format!("{:+.1} st", p.get(P::Bend)),
                12.,
                TEXT,
            );
            label(ui, 998., 638., "PEDAL", 10.5, DIM);
            ui.painter().circle_filled(
                pt(1051., 638.),
                3.5,
                if p.unit(P::Pedal) > 0.5 { MINT } else { INK },
            );
        }
    }
}

// Keep hit areas separate. Drag the face to change, double-click the face
// to reset and click the number for exact entry (including ms, s or kHz).
impl Panel {
    fn drag_value(&mut self, ui: &Ui, p: &mut Patch, id: P, r: Rect, horizontal: bool) -> bool {
        let resp = ui.interact(
            r,
            ui.id().with(("drag", id as usize, r.left() as i32)),
            e::Sense::click_and_drag(),
        );
        let info = &PARAMS[id as usize];
        if resp.double_clicked() {
            p.set_normalized(id as usize, info.initial());
        } else if resp.dragged() {
            let delta = resp.drag_delta();
            let shift = ui.input(|i| i.modifiers.shift);
            let change = if horizontal {
                delta.x / r.width() - delta.y / 140.
            } else {
                (delta.x - delta.y) / 145.
            };
            let orig = self
                .drag
                .filter(|(prev, _)| *prev == id)
                .map(|(_, v)| v)
                .unwrap_or(p.unit(id));
            let n = (orig + change * if shift { 0.11 } else { 1. }).clamp(0., 1.);
            self.drag = Some((id, n));
            p.set_normalized(id as usize, n);
        }
        let hot = resp.hovered() || resp.dragged();
        if hot {
            self.hint = format!("{}     /     {}", info.name, info.display(p.unit(id)));
        }
        hot
    }
    fn value(&mut self, ui: &mut Ui, p: &mut Patch, id: P, r: Rect, c: C) {
        let info = &PARAMS[id as usize];
        if let Some(entry) = self.entry.as_mut().filter(|en| en.id == id) {
            let mut close = false;
            ui.input(|i| {
                for event in &i.events {
                    match event {
                        e::Event::Text(s) if entry.text.len() < 22 => {
                            if entry.fresh {
                                entry.text.clear();
                            }
                            entry.text.push_str(s);
                            entry.fresh = false;
                            entry.invalid = false;
                        }
                        e::Event::Key {
                            key: e::Key::Backspace | e::Key::Delete,
                            pressed: true,
                            ..
                        } => {
                            if entry.fresh {
                                entry.text.clear();
                            } else {
                                entry.text.pop();
                            }
                            entry.fresh = false;
                            entry.invalid = false;
                        }
                        e::Event::Key {
                            key: e::Key::A,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.ctrl => entry.fresh = true,
                        _ => {}
                    }
                }
                let blur = i.pointer.any_pressed()
                    && !i.pointer.interact_pos().is_some_and(|pos| r.contains(pos));
                if i.key_pressed(e::Key::Enter) || blur {
                    if let Some(n) = info.parse(&entry.text) {
                        p.set_normalized(id as usize, n);
                        close = true;
                    } else {
                        entry.invalid = true;
                        close = blur;
                    }
                }
            });
            fill(ui, r, 3, WELL);
            outline(ui, r, 3, if entry.invalid { PEACH } else { VIOLET });
            if entry.fresh {
                fill(ui, r.shrink(2.), 2, tint(VIOLET, 0.29));
            }
            let text = format!("{}{}", entry.text, if entry.fresh { "" } else { "|" });
            ui.painter().with_clip_rect(r).text(
                r.center(),
                Align2::CENTER_CENTER,
                text,
                e::FontId::proportional(11.5),
                TEXT,
            );
            if close {
                self.entry = None;
            }
        } else {
            let resp = ui.interact(r, ui.id().with(("value", id as usize)), e::Sense::click());
            if resp.hovered() {
                fill(ui, r, 4, WELL);
            }
            if resp.clicked() {
                self.entry = Some(Entry {
                    id,
                    text: info.display(p.unit(id)),
                    fresh: true,
                    invalid: false,
                });
            }
            center(
                ui,
                r.center().x,
                r.center().y,
                param_text(*p, id),
                11.5,
                if resp.hovered() { TEXT } else { c },
            );
        }
    }
    fn compact(&mut self, ui: &mut Ui, p: &mut Patch, id: P, pos: Pos2, name: &str, c: C) {
        let Pos2 { x, y } = pos;
        let hot = self.drag_value(ui, p, id, rect(x - 20., y - 20., 40., 40.), false);
        dial(
            ui,
            pt(x, y),
            16.,
            p.unit(id),
            PARAMS[id as usize].normalized(0.),
            c,
            hot,
        );
        label(ui, x + 25., y - 8., name, 11.5, DIM);
        self.value(
            ui,
            p,
            id,
            rect(x + 19., y - 1., 70., 19.),
            if hot { c } else { TEXT },
        );
    }
    fn knob(&mut self, ui: &mut Ui, p: &mut Patch, id: P, o: Pos2, name: &str, c: C) {
        let hot = self.drag_value(ui, p, id, rect(o.x - 27., o.y - 26., 54., 47.), false);
        dial(
            ui,
            o,
            20.,
            p.unit(id),
            PARAMS[id as usize].normalized(0.),
            c,
            hot,
        );
        center(ui, o.x, o.y - 35., name, 11.5, if hot { TEXT } else { DIM });
        self.value(
            ui,
            p,
            id,
            rect(o.x - 35., o.y + 21., 70., 19.),
            if hot { c } else { TEXT },
        );
    }
    fn row(&mut self, ui: &mut Ui, p: &mut Patch, r: Rect, params: &[(P, &str)], c: C) {
        let w = r.width() / params.len() as f32;
        for (i, (id, name)) in params.iter().enumerate() {
            self.knob(
                ui,
                p,
                *id,
                pt(r.left() + w * (0.5 + i as f32), r.center().y),
                name,
                c,
            );
        }
    }
    fn list(&mut self, ui: &mut Ui, p: &mut Patch, id: P, r: Rect) {
        let Scale::List(names) = PARAMS[id as usize].scale else {
            return;
        };
        let active = p.get(id) as usize;
        let resp = ui.interact(r, ui.id().with(("list", id as usize)), e::Sense::click());
        fill(ui, r, 4, WELL);
        outline(ui, r, 4, if resp.hovered() { INK } else { EDGE });
        label(ui, r.left() + 10., r.center().y, names[active], 12., TEXT);
        let o = pt(r.right() - 13., r.center().y);
        path(
            ui,
            vec![o + v(-3., -1.5), o + v(0., 1.5), o + v(3., -1.5)],
            1.3,
            DIM,
        );
        let mut popup = e::Popup::menu(&resp).width(r.width().max(123.));
        if r.bottom() + names.len() as f32 * 27. > 654. && r.top() > names.len() as f32 * 27. {
            popup = popup.align(e::RectAlign::TOP_START);
        }
        popup.show(|ui| {
            ui.spacing_mut().item_spacing = v(0., 1.);
            ui.set_width((r.width() - 14.).max(116.));
            for (index, &s) in names.iter().enumerate() {
                let (r, resp) =
                    ui.allocate_exact_size(v(ui.available_width(), 22.), e::Sense::click());
                if resp.hovered() || index == active {
                    fill(
                        ui,
                        r,
                        3,
                        if resp.hovered() {
                            EDGE
                        } else {
                            tint(VIOLET, 0.14)
                        },
                    );
                }
                label(
                    ui,
                    r.left() + 6.,
                    r.center().y,
                    s,
                    12.,
                    if active == index { VIOLET } else { TEXT },
                );
                if resp.clicked() {
                    p.set(id, index as f32);
                    ui.close();
                }
            }
        });
    }
    fn slider(&mut self, ui: &mut Ui, p: &mut Patch, r: Rect, id: P, name: &str, c: C) {
        label(ui, r.left(), r.center().y, name, 12., DIM);
        let track = rect(r.left() + 102., r.center().y - 11., r.width() - 181., 22.);
        let hot = self.drag_value(ui, p, id, track, true);
        let y = track.center().y;
        let x = track.left() + p.unit(id) * track.width();
        let origin = track.left() + PARAMS[id as usize].normalized(0.) * track.width();
        fill(ui, rect(track.left(), y - 2., track.width(), 4.), 2, EDGE);
        fill(
            ui,
            rect(x.min(origin), y - 2., (x - origin).abs(), 4.),
            2,
            c,
        );
        ui.painter()
            .circle_filled(pt(x, y), if hot { 5.5 } else { 4. }, c);
        self.value(ui, p, id, rect(r.right() - 70., y - 10., 70., 20.), TEXT);
    }
}
