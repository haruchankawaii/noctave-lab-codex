use super::*;
const ROWS: usize = 10;
impl Panel {
    pub(super) fn library(&mut self, ui: &mut Ui, p: &mut Patch) {
        box_at(ui, rect(12., 110., 206., 492.));
        box_at(ui, rect(226., 110., 842., 492.));
        title(ui, 29., 137., "Collection", VIOLET);
        let stars = self.browser.stars;
        if pill(ui, rect(24., 164., 182., 31.), "Favorites", stars) {
            self.browser.stars = !stars;
            self.browser.offset = 0;
        }
        star(ui, pt(44., 180.), 7., stars);
        line(ui, pt(26., 210.), pt(204., 210.), 1., EDGE);
        for (k, s) in std::iter::once("All sounds")
            .chain(CATEGORIES.iter().copied())
            .enumerate()
        {
            let y = 224. + k as f32 * 40.;
            let r = rect(24., y, 182., 34.);
            let count = factory()
                .iter()
                .enumerate()
                .filter(|(i, a)| {
                    (k == 0 || a.category + 1 == k) && (!stars || self.favorites.contains(*i))
                })
                .count();
            let resp = ui.interact(r, ui.id().with(("filter", k)), e::Sense::click());
            if resp.clicked() {
                self.browser.filter = k;
                self.browser.offset = 0;
            }
            let on = self.browser.filter == k;
            if on || resp.hovered() {
                fill(ui, r, 5, if on { tint(VIOLET, 0.15) } else { EDGE });
            }
            label(ui, 38., y + 17., s, 13., if on { VIOLET } else { TEXT });
            center(ui, 178., y + 17., count, 12., if on { VIOLET } else { DIM });
        }

        let input = rect(242., 124., 355., 32.);
        fill(ui, input, 5, WELL);
        ui.painter()
            .circle_stroke(pt(259., 139.), 5., Stroke::new(1.5_f32, DIM));
        line(ui, pt(263., 143.), pt(267., 147.), 1.4, DIM);
        let resp = ui.put(
            input
                .shrink2(v(11., 5.))
                .translate(v(20., 0.))
                .shrink2(v(10., 0.)),
            e::TextEdit::singleline(&mut self.browser.search)
                .hint_text("Search by preset or category")
                .font(e::FontId::proportional(13.))
                .frame(false),
        );
        self.browser.focus = resp.has_focus();
        if resp.changed() {
            self.browser.offset = 0;
        }
        if !self.browser.search.is_empty() && pill(ui, rect(603., 125., 61., 30.), "Clear", false) {
            self.browser.search.clear();
            self.browser.offset = 0;
        }
        let query = self.browser.search.trim().to_ascii_lowercase();
        let category = self.browser.filter;
        let results: Vec<_> = factory()
            .iter()
            .enumerate()
            .filter(|(i, a)| {
                (!stars || self.favorites.contains(*i))
                    && (category == 0 || category == a.category + 1)
                    && (query.is_empty()
                        || a.name.to_ascii_lowercase().contains(&query)
                        || CATEGORIES[a.category].to_ascii_lowercase().contains(&query))
            })
            .collect();
        let max = results.len().saturating_sub(ROWS);
        if std::mem::take(&mut self.browser.reveal)
            && let Some(pos) = results
                .iter()
                .position(|&(id, _)| id == p.get(P::Preset) as usize)
        {
            self.browser.offset = pos / ROWS * ROWS;
        }
        let delta = ui.input(|i| i.raw_scroll_delta.y);
        if delta != 0. {
            self.browser.offset = self
                .browser
                .offset
                .saturating_add_signed(-(delta / 26.).round() as isize);
        }
        self.browser.offset = self.browser.offset.min(max);
        let first = self.browser.offset;
        label(
            ui,
            695.,
            140.,
            format!("{} sounds", results.len()),
            12.,
            DIM,
        );
        if pill(ui, rect(895., 125., 153., 30.), "Return to editor", true) {
            self.page(self.last_tab);
        }
        for (x, s) in [
            (264., "PRESET"),
            (562., "CATEGORY"),
            (722., "OSCILLATOR C"),
            (892., "PATTERN"),
        ] {
            label(ui, x, 181., s, 10.5, INK);
        }
        if results.is_empty() {
            center(ui, 648., 366., "No sounds match these filters.", 14., DIM);
        }
        let id = p.get(P::Preset) as usize;
        if !self.browser.focus {
            let change = ui.input(|i| {
                if i.key_pressed(e::Key::ArrowDown) {
                    1
                } else if i.key_pressed(e::Key::ArrowUp) {
                    -1
                } else {
                    0
                }
            });
            if change != 0 && !results.is_empty() {
                let k = results
                    .iter()
                    .position(|&(i, _)| i == id)
                    .map_or(0, |k| k.saturating_add_signed(change))
                    .min(results.len() - 1);
                self.select(p, P::Preset, results[k].0);
                self.browser.offset = first.min(k).max((k + 1).saturating_sub(ROWS));
            }
            if ui.input(|i| i.key_pressed(e::Key::Escape) || i.key_pressed(e::Key::Enter)) {
                self.page(self.last_tab);
            }
        }
        for (j, &(i, a)) in results.iter().skip(first).take(ROWS).enumerate() {
            let y = 199. + j as f32 * 35.;
            let r = rect(240., y, 802., 34.);
            let resp = ui.interact(
                rect(240., y, 763., 34.),
                ui.id().with(("sound", i)),
                e::Sense::click(),
            );
            if i == id || resp.hovered() {
                fill(ui, r, 4, if i == id { tint(VIOLET, 0.14) } else { EDGE });
            }
            if resp.clicked() {
                self.select(p, P::Preset, i);
            }
            if resp.double_clicked() {
                self.page(self.last_tab);
            }
            label(
                ui,
                264.,
                y + 17.,
                a.name,
                13.,
                if i == id { VIOLET } else { TEXT },
            );
            label(ui, 562., y + 17., CATEGORIES[a.category], 12., DIM);
            label(
                ui,
                722.,
                y + 17.,
                param_text(a.editions[0], P::TableC),
                12.,
                DIM,
            );
            label(
                ui,
                892.,
                y + 17.,
                param_text(a.editions[0], P::Pattern),
                12.,
                DIM,
            );
            self.favorite(ui, i, pt(1023., y + 17.));
        }
        if max > 0 {
            let bar = rect(1046., 199., 12., 350.);
            let h = (350. * ROWS as f32 / results.len() as f32).max(24.);
            let resp = ui.interact(bar, ui.id().with("scrollbar"), e::Sense::click_and_drag());
            if (resp.clicked() || resp.dragged())
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.browser.offset = (((pos.y - bar.top() - h * 0.5) / (350. - h)).clamp(0., 1.)
                    * max as f32)
                    .round() as usize;
            }
            fill(
                ui,
                rect(
                    1050.,
                    bar.top() + (350. - h) * first as f32 / max as f32,
                    4.,
                    h,
                ),
                2,
                INK,
            );
        }
        if pill(ui, rect(245., 558., 89., 31.), "Previous", false) {
            self.browser.offset = first.saturating_sub(ROWS);
        }
        if pill(ui, rect(340., 558., 69., 31.), "Next", false) {
            self.browser.offset = (first + ROWS).min(max);
        }
        label(
            ui,
            446.,
            574.,
            format!(
                "{} – {} of {}",
                (first + 1).min(results.len()),
                (first + ROWS).min(results.len()),
                results.len()
            ),
            12.,
            DIM,
        );
        label(
            ui,
            715.,
            574.,
            "Double-click a sound to return to the editor.",
            11.5,
            INK,
        );
    }
}
