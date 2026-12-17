use super::*;

const VISIBLE: usize = 14;
const ROW: f32 = 32.;
const Y: f32 = 202.;

impl Panel {
    pub(super) fn rebuild(&mut self) {
        let search = self.query.trim().to_lowercase();
        self.list.clear();
        self.list
            .extend(PRESETS.iter().enumerate().filter_map(|(index, p)| {
                let family = contract::family(index);
                let allowed = (self.section == 0 || family == SECTIONS[self.section])
                    && (!self.starred || self.favorites.contains(index));
                if !allowed {
                    return None;
                }
                let matched = search.is_empty() || {
                    let bag = format!("{} {} {}", family, p.name, p.category).to_lowercase();
                    search.split_whitespace().all(|term| bag.contains(term))
                };
                matched.then_some(index)
            }));
        self.top = self.top.min(self.list.len().saturating_sub(VISIBLE));
    }
    pub(super) fn reveal(&mut self, index: usize) {
        if let Some(n) = self.list.iter().position(|&id| id == index) {
            if n < self.top {
                self.top = n
            }
            if n >= self.top + VISIBLE {
                self.top = n + 1 - VISIBLE;
            }
        }
    }
    pub(super) fn step(&mut self, p: &mut Patch, dir: isize) {
        if self.list.is_empty() {
            return;
        }
        let n = self.list.len() as isize;
        let i = self
            .list
            .iter()
            .position(|&id| id == p.program())
            .map_or_else(
                || if dir < 0 { n - 1 } else { 0 },
                |i| (i as isize + dir).rem_euclid(n),
            );
        self.choose(p, self.list[i as usize]);
    }
    fn choose(&mut self, p: &mut Patch, index: usize) {
        p.apply(P::Program as usize, PARAMS[0].normalized(index as f32));
        self.disconnect_pointer();
        self.editing = None;
        self.reveal(index);
    }
    pub(super) fn favorite(&mut self, index: usize) {
        self.error = self.favorites.toggle(index).is_err();
        self.rebuild();
    }
    pub(super) fn library(&mut self, ui: &mut Ui, p: &mut Patch) {
        ui.painter()
            .rect_filled(rect(0., 110., 282., 554.), 0, IVORY);
        stroke(ui, pt(281.5, 110.), pt(281.5, 664.), 1., LINE);
        let search = rect(17., 128., 204., 35.);
        let focus = Id::new("query");
        let has_focus = ui.memory(|m| m.has_focus(focus));
        outline(ui, search, 7, PAPER, if has_focus { BRASS } else { LINE });
        let lens = pt(34., 144.);
        ui.painter()
            .circle_stroke(lens, 5.6, Stroke::new(1.4_f32, MUTED));
        stroke(ui, lens + v(4., 4.), lens + v(8., 8.), 1.4, MUTED);
        let response = ui.put(
            rect(51., 132., 144., 27.),
            e::TextEdit::singleline(&mut self.query)
                .id(focus)
                .hint_text("Search presets")
                .font(font(13.5))
                .margin(e::Margin::symmetric(0, 4))
                .char_limit(80)
                .frame(false),
        );
        let mut refresh = response.changed();
        if !self.query.is_empty() {
            let b = interact(ui, "clear-search", rect(195., 131., 24., 29.));
            let c = b.rect.center();
            for d in [-4., 4.] {
                stroke(ui, c + v(-4., d), c + v(4., -d), 1.25, MUTED);
            }
            if b.clicked() {
                self.query.clear();
                refresh = true;
            }
        }
        if has_focus && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.query.clear();
            refresh = true;
        }
        let fav = rect(229., 128., 36., 35.);
        let b = interact(ui, "star-filter", fav);
        outline(
            ui,
            fav,
            7,
            if self.starred {
                SAND
            } else if b.hovered() {
                HOVER
            } else {
                PAPER
            },
            if self.starred { BRASS } else { LINE },
        );
        star(ui, fav.center(), 9., self.starred, STEEL);
        if b.clicked() {
            self.starred = !self.starred;
            refresh = true;
        }
        if refresh {
            self.top = 0;
            self.rebuild();
        }
        if has_focus
            && ui.input(|i| i.key_pressed(Key::Enter))
            && let Some(&i) = self.list.first()
        {
            self.choose(p, i);
        }
        if !has_focus && self.editing.is_none() {
            for (key, dir) in [
                (Key::ArrowDown, 1),
                (Key::ArrowUp, -1),
                (Key::PageDown, 14),
                (Key::PageUp, -14),
            ] {
                if ui.input(|i| i.key_pressed(key)) {
                    self.step(p, dir);
                }
            }
        }
        tracked(
            ui,
            pt(22., 185.),
            if self.starred {
                "FAVORITES"
            } else {
                "FACTORY PRESETS"
            },
            10.5,
            MUTED,
            1.35,
        );
        text(
            ui,
            pt(258., 185.),
            RIGHT,
            &self.list.len().to_string(),
            12.,
            MUTED,
        );
        let area = rect(0., Y, 282., ROW * VISIBLE as f32);
        let max = self.list.len().saturating_sub(VISIBLE);
        if ui.rect_contains_pointer(area) {
            let dy = ui.input(|i| i.raw_scroll_delta.y);
            if dy != 0. {
                let rows = (dy.abs() / ROW).round().max(1.) as isize;
                self.top = self
                    .top
                    .saturating_add_signed(if dy < 0. { rows } else { -rows })
                    .min(max);
            }
        }
        if max > 0 {
            let rail = rect(268., Y, 11., area.height());
            let b = ui.interact(rail, Id::new("library-scroll"), Sense::click_and_drag());
            let height = (rail.height() * VISIBLE as f32 / self.list.len() as f32).max(24.);
            let span = rail.height() - height;
            let y = rail.top() + self.top as f32 / max as f32 * span;
            if let Some(pos) = b.interact_pointer_pos() {
                let shift = if (y..=y + height).contains(&pos.y) {
                    pos.y - y
                } else {
                    height * 0.5
                };
                let grab = *self.list_drag.get_or_insert(shift);
                self.top = (((pos.y - grab - rail.top()) / span).clamp(0., 1.) * max as f32).round()
                    as usize;
            } else {
                self.list_drag = None;
            }
            ui.painter().rect_filled(
                rect(271., y, 4., height),
                2,
                if b.hovered() || b.dragged() {
                    MUTED
                } else {
                    C::from_rgb(204, 201, 192)
                },
            );
        }
        if self.list.is_empty() {
            text(
                ui,
                pt(141., 353.),
                MID,
                if self.starred && self.query.is_empty() {
                    "No favorites here"
                } else {
                    "No matching presets"
                },
                15.,
                INK,
            );
            let b = interact(ui, "all-again", rect(60., 369., 162., 34.));
            text(ui, b.rect.center(), MID, "Show all presets", 13., BROWN);
            if b.clicked() {
                self.starred = false;
                self.section = 0;
                self.query.clear();
                self.rebuild();
            }
            return;
        }
        for n in 0..VISIBLE {
            let Some(&idx) = self.list.get(self.top + n) else {
                break;
            };
            let y = Y + n as f32 * ROW;
            let r = rect(10., y, 256., 31.);
            let sel = idx == p.program();
            let name = interact(ui, ("program", idx), rect(10., y, 225., 31.));
            let pin = interact(ui, ("pin", idx), rect(235., y, 31., 31.));
            if sel || name.hovered() || pin.hovered() {
                ui.painter()
                    .rect_filled(r, 5, if sel { SAND } else { HOVER });
            }
            if sel {
                ui.painter()
                    .rect_filled(rect(10., y + 6., 3., 19.), 1, GOLD);
            }
            let label = PRESETS[idx].name;
            let mut size = 13.8;
            while size > 11.
                && ui
                    .painter()
                    .layout_no_wrap(label.to_owned(), font(size), INK)
                    .size()
                    .x
                    > 210.
            {
                size -= 0.4;
            }
            text(
                ui,
                pt(23., y + 15.),
                LEFT,
                label,
                size,
                if sel { BROWN } else { INK },
            );
            star(
                ui,
                pin.rect.center(),
                7.5,
                self.favorites.contains(idx),
                if sel || pin.hovered() {
                    GOLD
                } else {
                    C::from_rgb(178, 181, 180)
                },
            );
            if name.clicked() {
                self.choose(p, idx);
            }
            if pin.clicked() {
                self.favorite(idx);
                break;
            }
        }
    }
}
