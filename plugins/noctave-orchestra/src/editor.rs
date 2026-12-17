//! Fixed concert-desk editor. Rendering and preset searches run on the UI
//! thread; the processor only receives normalized edits or a preview key.
use crate::{
    contract::{self, PREVIEW},
    favorites::Favorites,
    gallery,
    monitor::Monitor,
    patch::{Family, GALLERY_START, P, PARAMS, PARTS, PRESETS, Patch},
    scenes::{Desk, SCORES},
};
use egui::{
    self as e, Align2, Color32 as C, FontFamily, FontId, Id, Key, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, pos2 as pt, vec2 as v,
};
use std::sync::Weak;
mod controls;
mod keyboard;
mod library;
mod options;

const PAPER: C = C::from_rgb(255, 254, 251);
const IVORY: C = C::from_rgb(249, 248, 244);
const INK: C = C::from_rgb(30, 44, 60);
const STEEL: C = C::from_rgb(80, 94, 110);
const MUTED: C = C::from_rgb(106, 113, 120);
const LINE: C = C::from_rgb(225, 223, 215);
const SAND: C = C::from_rgb(241, 233, 214);
const HOVER: C = C::from_rgb(243, 241, 235);
const GOLD: C = C::from_rgb(163, 117, 50);
const BRASS: C = C::from_rgb(188, 146, 79);
const BROWN: C = C::from_rgb(121, 81, 31);
const MID: Align2 = Align2::CENTER_CENTER;
const LEFT: Align2 = Align2::LEFT_CENTER;
const RIGHT: Align2 = Align2::RIGHT_CENTER;
const SECTIONS: [&str; 10] = [
    "All sections",
    "Ensemble",
    "Strings",
    "Woodwinds",
    "Brass",
    "Voices",
    "Percussion",
    "Harp",
    "Keys",
    "Mallets",
];

pub fn style(ctx: &e::Context) {
    let mut s = (*ctx.style()).clone();
    s.visuals = e::Visuals::light();
    s.visuals.override_text_color = Some(INK);
    s.visuals.panel_fill = PAPER;
    s.visuals.window_fill = PAPER;
    s.visuals.extreme_bg_color = PAPER;
    s.visuals.faint_bg_color = IVORY;
    s.visuals.selection.bg_fill = SAND;
    s.visuals.selection.stroke = Stroke::new(1f32, INK);
    s.visuals.widgets.hovered.bg_fill = HOVER;
    s.visuals.widgets.active.bg_fill = SAND;
    s.visuals.widgets.hovered.bg_stroke = Stroke::new(1f32, BRASS);
    s.visuals.widgets.active.bg_stroke = Stroke::new(1f32, GOLD);
    s.animation_time = 0.;
    s.spacing.item_spacing = v(6., 5.);
    ctx.set_style(s);
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pt(x, y), v(w, h))
}
fn stroke(ui: &Ui, a: Pos2, b: Pos2, width: f32, color: C) {
    ui.painter().line_segment([a, b], Stroke::new(width, color));
}
fn outline(ui: &Ui, r: Rect, radius: u8, fill: C, edge: C) {
    ui.painter()
        .rect(r, radius, fill, Stroke::new(1f32, edge), StrokeKind::Inside);
}
fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Caslon".into()))
}
fn text(ui: &Ui, p: Pos2, align: Align2, s: &str, size: f32, c: C) {
    ui.painter().text(p, align, s, font(size), c);
}
fn tracked(ui: &Ui, p: Pos2, s: &str, size: f32, c: C, space: f32) {
    let mut job = e::text::LayoutJob::default();
    job.append(
        s,
        0.,
        e::TextFormat {
            font_id: font(size),
            color: c,
            extra_letter_spacing: space,
            ..Default::default()
        },
    );
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter()
        .galley(p - v(0., galley.size().y * 0.5), galley, c);
}
fn interact(ui: &Ui, id: impl std::hash::Hash, r: Rect) -> Response {
    ui.interact(r, Id::new(id), Sense::click())
        .on_hover_cursor(e::CursorIcon::PointingHand)
}
fn star(ui: &Ui, p: Pos2, r: f32, on: bool, ink: C) {
    let mut path = Vec::with_capacity(11);
    for i in 0..10 {
        let a = (i as f32 / 5. - 0.5) * std::f32::consts::PI;
        path.push(p + v(a.cos(), a.sin()) * (if i % 2 == 0 { r } else { r * 0.51 }));
    }
    if on {
        for i in (0..10).step_by(2) {
            ui.painter().add(Shape::convex_polygon(
                vec![p, path[(i + 9) % 10], path[i], path[i + 1]],
                BRASS,
                Stroke::NONE,
            ));
        }
    }
    ui.painter().add(Shape::closed_line(
        path,
        Stroke::new(1.2_f32, if on { GOLD } else { ink }),
    ));
}
fn chevron(ui: &Ui, c: Pos2, d: f32, color: C) {
    ui.painter().add(Shape::line(
        vec![
            c + v(-d * 2.2, -4.4),
            c + v(d * 2.2, 0.),
            c + v(-d * 2.2, 4.4),
        ],
        Stroke::new(1.55_f32, color),
    ));
}

pub struct Panel {
    favorites: Favorites,
    section: usize,
    query: String,
    starred: bool,
    top: usize,
    list: Vec<usize>,
    last: Option<usize>,
    editing: Option<P>,
    entry: String,
    drag: Option<(P, f32)>,
    keys: [u64; 2],
    link: Weak<Monitor>,
    pressed: Option<u8>,
    art: Option<(Family, e::TextureHandle)>,
    error: bool,
    settings: bool,
    list_drag: Option<f32>,
    space: bool,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            favorites: Favorites::orchestra(),
            section: 0,
            query: String::new(),
            starred: false,
            top: 0,
            list: Vec::new(),
            last: None,
            editing: None,
            entry: String::new(),
            drag: None,
            keys: [0; 2],
            link: Weak::new(),
            pressed: None,
            art: None,
            error: false,
            settings: false,
            list_drag: None,
            space: false,
        }
    }
}

impl Panel {
    pub fn refresh(&mut self, link: Weak<Monitor>, poll: bool) -> bool {
        let active = link.upgrade().map_or([0; 2], |m| m.active());
        let changed = self.keys != active || !Weak::ptr_eq(&link, &self.link);
        self.keys = active;
        self.link = link;
        if poll && self.favorites.refresh() {
            self.rebuild();
            return true;
        }
        changed
    }
    pub fn disconnect_pointer(&mut self) {
        self.pressed = None;
        if let Some(link) = self.link.upgrade() {
            link.stop();
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, p: &mut Patch) {
        let program = p.program();
        if self.last != Some(program) {
            self.last = Some(program);
            self.editing = None;
            self.drag = None;
            self.disconnect_pointer();
            self.rebuild();
            self.reveal(program);
        }
        ui.painter()
            .rect_filled(rect(0., 0., 1080., 664.), 0, PAPER);
        self.header(ui, p);
        self.library(ui, p);
        self.plate(ui, p);
        self.articulations(ui, p);
        if self.settings {
            self.options(ui, p);
        } else {
            self.macros(ui, p);
            self.keyboard(ui, p);
        }
        if self.error {
            let r = rect(18., 595., 246., 43.);
            outline(ui, r, 7, PAPER, BRASS);
            text(ui, r.center(), MID, "Could not save favorite", 13., BROWN);
            if interact(ui, "dismiss", r).clicked() {
                self.error = false;
            }
        }
    }
    fn header(&mut self, ui: &mut Ui, p: &mut Patch) {
        // A folded N cut from parallel engraving lines.
        for n in 0..4 {
            let t = n as f32 * 2.5;
            let line = vec![
                pt(24. + t, 45. - t),
                pt(24. + t, 18. + t),
                pt(47. + t, 41. + t),
                pt(47. + t, 14. + t),
            ];
            ui.painter().add(Shape::line(
                line,
                Stroke::new(1.7_f32, if n == 0 { BRASS } else { INK }),
            ));
        }
        ui.painter()
            .text(pt(71., 32.), LEFT, "Noctave", serif(25.), INK);
        tracked(ui, pt(178., 33.), "ORCHESTRA", 12., BROWN, 2.05);
        self.output(ui, p);
        let r = rect(975., 15., 83., 33.);
        let reset = interact(ui, "reset-preset", r);
        if reset.hovered() {
            ui.painter().rect_filled(r, 6, HOVER);
        }
        let c = pt(993., 31.);
        ui.painter().add(Shape::line(
            (0..24)
                .map(|i| {
                    let a = -2.32 + i as f32 / 23. * 5.5;
                    c + v(a.cos(), a.sin()) * 6.7
                })
                .collect(),
            Stroke::new(1.35_f32, STEEL),
        ));
        stroke(ui, c + v(-5., -4.), c + v(-4.5, -9.), 1.4, STEEL);
        stroke(ui, c + v(-5., -4.), c + v(0., -4.), 1.4, STEEL);
        text(ui, pt(1011., 31.), LEFT, "Reset", 14., STEEL);
        if reset.clicked() {
            let mut fresh = Patch::from_program(p.program());
            fresh.0[P::Bend as usize..].copy_from_slice(&p.0[P::Bend as usize..]);
            *p = fresh;
            self.editing = None;
        }
        stroke(ui, pt(0., 63.5), pt(1080., 63.5), 1., LINE);
        stroke(ui, pt(0., 109.5), pt(1080., 109.5), 1., LINE);
        let edges = [
            11., 139., 255., 353., 489., 575., 670., 807., 883., 959., 1069.,
        ];
        for (i, label) in SECTIONS.iter().enumerate() {
            let tab = rect(edges[i], 64., edges[i + 1] - edges[i], 45.);
            let b = interact(ui, ("section-tab", i), tab);
            let selected = i == self.section;
            let color = if selected {
                BROWN
            } else if b.hovered() {
                INK
            } else {
                STEEL
            };
            if b.hovered() && !selected {
                ui.painter().rect_filled(tab.shrink2(v(3., 5.)), 5, HOVER);
            }
            let label_rect = ui
                .painter()
                .text(tab.center(), MID, label, font(14.), color);
            if selected {
                ui.painter().rect_filled(
                    rect(label_rect.left() - 3., 107., label_rect.width() + 6., 3.),
                    1,
                    GOLD,
                );
            }
            if b.clicked() {
                self.section = i;
                self.query.clear();
                self.top = 0;
                self.rebuild();
            }
        }
    }
    fn plate(&mut self, ui: &mut Ui, p: &mut Patch) {
        let idx = p.program();
        let preset = &PRESETS[idx];
        let family = preset.family;
        if self.art.as_ref().is_none_or(|(old, _)| *old != family) {
            macro_rules! plate {
                ($file:literal) => {
                    include_bytes!(concat!(env!("OUT_DIR"), "/", $file, ".rgb"))
                };
            }
            let data = match family {
                Family::Ensemble => plate!("hall"),
                Family::Strings => plate!("strings"),
                Family::Woodwinds => plate!("winds"),
                Family::Brass => plate!("brass"),
                Family::Voices => plate!("voices"),
                Family::Percussion => plate!("percussion"),
                Family::Harp => plate!("harp"),
                Family::Keys => plate!("keys"),
                Family::Mallets => plate!("mallets"),
            };
            self.art = Some((
                family,
                ui.ctx().load_texture(
                    "engraving",
                    e::ColorImage::from_rgb([798, 238], data),
                    e::TextureOptions::NEAREST,
                ),
            ));
        }
        let id = self.art.as_ref().unwrap().1.id();
        ui.painter().image(
            id,
            rect(282., 110., 798., 238.),
            rect(0., 0., 1., 1.),
            C::WHITE,
        );
        stroke(ui, pt(317., 157.), pt(344., 157.), 1.4, GOLD);
        let tag = if preset.category.eq_ignore_ascii_case(contract::family(idx)) {
            preset.category.to_owned()
        } else {
            format!("{}  /  {}", contract::family(idx), preset.category)
        };
        tracked(ui, pt(355., 157.), &tag.to_uppercase(), 11., BROWN, 1.5);
        let mut title = None;
        for size in [36., 33., 30., 27., 24.] {
            let g = ui
                .painter()
                .layout(preset.name.to_owned(), serif(size), INK, 320.);
            let fits = g.size().y <= 90.;
            title = Some(g);
            if fits {
                break;
            }
        }
        let g = title.unwrap();
        ui.painter()
            .galley(pt(315., 218. - g.size().y * 0.5), g, INK);
        for (i, x) in [317., 360., 412.].into_iter().enumerate() {
            let r = rect(x, 275., 35., 35.);
            let b = interact(ui, ("navigation", i), r);
            let c = r.center();
            ui.painter().circle(
                c,
                17.,
                if b.hovered() {
                    PAPER
                } else {
                    C::from_white_alpha(122)
                },
                Stroke::new(1f32, C::from_rgb(211, 191, 154)),
            );
            if i < 2 {
                chevron(ui, c, if i == 0 { -1. } else { 1. }, INK);
                if b.clicked() {
                    self.step(p, if i == 0 { -1 } else { 1 });
                }
            } else {
                star(ui, c, 9., self.favorites.contains(idx), BROWN);
                if b.clicked() {
                    self.favorite(idx);
                }
            }
        }
        stroke(ui, pt(282., 348.), pt(1080., 348.), 1., LINE);
    }
}
