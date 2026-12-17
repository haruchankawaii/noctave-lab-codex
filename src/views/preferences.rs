//! Per-user Studio preferences. No project fields or audio routing are serialized.
use super::{BottomTab, DawUi, WorkspaceTab, inspector, library, theme};
use eframe::egui::{Context, Id, Ui};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct LibraryHistory {
    pub favorites: std::collections::HashSet<u64>,
    pub recent: Vec<u64>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Layout {
    workspace: WorkspaceTab,
    tab: BottomTab,
    panels: [bool; 3],
    widths: [f32; 3],
    zoom: f32,
    light: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Prefs {
    history: LibraryHistory,
    slots: [Option<Layout>; 3],
}
#[derive(Clone, Default)]
struct Storage {
    prefs: Prefs,
    path: Option<PathBuf>,
}
impl LibraryHistory {
    fn migrate_orchestra(&mut self) {
        use crate::plugins::orchestra::{CLASS, LEGACY};
        if self.favorites.is_empty() && self.recent.is_empty() {
            return;
        }
        let mut changed = false;
        let mut remap = |old: Id, new: Id| {
            if self.favorites.remove(&old.value()) {
                self.favorites.insert(new.value());
            }
            for value in &mut self.recent {
                if *value == old.value() {
                    *value = new.value();
                    changed = true;
                }
            }
        };
        for family in &LEGACY {
            remap(Id::new(("plugin", family.class)), Id::new(("plugin", CLASS)));
            for index in 0..family.count {
                remap(
                    Id::new(("factory", family.class, index as u32)),
                    Id::new(("factory", CLASS, (family.first + index) as u32)),
                );
            }
        }
        if changed {
            let mut seen = std::collections::HashSet::new();
            self.recent.retain(|id| seen.insert(*id));
        }
    }
}

fn key() -> Id {
    Id::new("noctave.preferences.v1")
}
pub fn initialize(ctx: &Context, root: &std::path::Path) {
    let path = root.join("studio-v1.json");
    let mut prefs: Prefs = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    prefs.history.migrate_orchestra();
    ctx.data_mut(|d| {
        d.insert_temp(
            key(),
            Storage {
                prefs,
                path: Some(path),
            },
        )
    });
}
fn current(ctx: &Context) -> Storage {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}
fn write(ctx: &Context, s: &mut DawUi, storage: Storage) {
    if let Some(path) = &storage.path {
        let save = serde_json::to_vec_pretty(&storage.prefs)
            .map_err(|e| e.to_string())
            .and_then(|bytes| crate::model::atomic_write(path, &bytes, false));
        if let Err(e) = save {
            s.status_toast = format!("Could not save workspace preferences: {e}");
        }
    }
    ctx.data_mut(|d| d.insert_temp(key(), storage));
}
pub(super) fn history(ctx: &Context) -> LibraryHistory {
    current(ctx).prefs.history
}
pub(super) fn save_history(ctx: &Context, s: &mut DawUi, h: LibraryHistory) {
    let mut v = current(ctx);
    v.prefs.history = h;
    write(ctx, s, v);
}
impl Layout {
    fn capture(ctx: &Context, s: &DawUi) -> Self {
        Self {
            workspace: s.workspace,
            tab: s.bottom_tab,
            panels: [s.show_library, s.show_inspector, s.show_bottom_dock],
            widths: [
                library::preferred_width(ctx),
                inspector::preferred_width(ctx),
                ctx.data(|d| d.get_temp(Id::new("workspace_bottom_dock_h")))
                    .unwrap_or(285.),
            ],
            zoom: s.pixels_per_beat,
            light: theme::is_light(),
        }
    }
    fn restore(&self, ctx: &Context, s: &mut DawUi) {
        s.workspace = self.workspace;
        s.bottom_tab = self.tab;
        [s.show_library, s.show_inspector, s.show_bottom_dock] = self.panels;
        s.pixels_per_beat = self.zoom.clamp(12., 160.);
        ctx.data_mut(|d| {
            for (k, v) in [
                "library_panel_width",
                "inspector_panel_width",
                "workspace_bottom_dock_h",
            ]
            .into_iter()
            .zip(self.widths)
            {
                d.insert_temp(Id::new(k), v.clamp(120., 2500.))
            }
            d.remove::<(bool, bool, bool)>(Id::new("pre_mix_panels"));
        });
        library::set_expanded(ctx, false);
        if self.light != theme::is_light() {
            theme::toggle_theme(ctx)
        }
    }
}
pub(super) fn menu(ui: &mut Ui, s: &mut DawUi) {
    ui.menu_button("Workspaces", |ui| {
        let mut current = current(ui.ctx());
        for i in 0..3 {
            ui.horizontal(|ui| {
                let slot = &current.prefs.slots[i];
                let name = slot
                    .as_ref()
                    .map(|l| format!("{:?}", l.workspace))
                    .unwrap_or_else(|| "Empty".into());
                if ui
                    .add_enabled(
                        slot.is_some(),
                        eframe::egui::Button::new(format!("{}  {name}", i + 1))
                            .min_size(eframe::egui::vec2(110., 26.)),
                    )
                    .clicked()
                {
                    if let Some(l) = slot {
                        l.restore(ui.ctx(), s)
                    }
                    ui.close();
                }
                if ui
                    .button(if slot.is_some() { "Update" } else { "Save" })
                    .clicked()
                {
                    current.prefs.slots[i] = Some(Layout::capture(ui.ctx(), s));
                    write(ui.ctx(), s, current.clone());
                    ui.close();
                }
            });
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspaces_and_library_survive_restart_without_editing_session() {
        let tmp = tempfile::tempdir().unwrap();
        let c = Context::default();
        initialize(&c, tmp.path());
        let mut ui = DawUi::new();
        let original = serde_json::to_vec(&ui.project).unwrap();
        ui.pixels_per_beat = 72.;
        ui.show_library = true;
        let mut v = current(&c);
        v.prefs.slots[1] = Some(Layout::capture(&c, &ui));
        v.prefs.history.recent.push(81);
        v.prefs.history.favorites.insert(81);
        write(&c, &mut ui, v);
        let ctx = Context::default();
        initialize(&ctx, tmp.path());
        ui.pixels_per_beat = 21.;
        ui.show_library = false;
        current(&ctx).prefs.slots[1]
            .as_ref()
            .unwrap()
            .restore(&ctx, &mut ui);
        assert!(history(&ctx).favorites.contains(&81) && history(&ctx).recent == [81]);
        assert!(ui.show_library);
        assert_eq!(ui.pixels_per_beat, 72.);
        assert_eq!(serde_json::to_vec(&ui.project).unwrap(), original);
    }
}

#[cfg(test)]
mod orchestra_tests {
    use super::*;
    use crate::plugins::orchestra::{CLASS, LEGACY};

    #[test]
    fn favorites_and_recents_follow_consolidated_programs_only_once() {
        let mut history = LibraryHistory::default();
        for section in &LEGACY {
            let id = Id::new(("factory", section.class, 3_u32)).value();
            history.favorites.insert(id);
            history.recent.push(id);
        }
        history.migrate_orchestra();
        history.migrate_orchestra();
        assert_eq!(history.favorites.len(), 4);
        for (n, section) in LEGACY.iter().enumerate() {
            let id = Id::new(("factory", CLASS, (section.first + 3) as u32)).value();
            assert!(history.favorites.contains(&id));
            assert_eq!(history.recent[n], id);
        }
    }
}
