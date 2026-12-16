//! A file per personal rig. Scanning the library never reads model/sample data.
use super::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicU64,
};

const LIMIT: usize = 12 * 1024 * 1024;
const EXT: &str = "nforge";
#[derive(Clone, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
struct Rig {
    version: u8,
    name: String,
    patch: Patch,
    files: Assets,
}
fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.trim() == n
        && n.chars().count() <= 42
        && !n.ends_with('.')
        && !n
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
}
fn home() -> PathBuf {
    path().with_file_name("Forge Rigs")
}
fn target(dir: &Path, n: &str) -> Result<PathBuf, String> {
    if !valid_name(n) {
        return Err("Use 1–42 characters without file path symbols".into());
    }
    Ok(dir.join(format!("Rig - {n}.{EXT}")))
}
impl Rig {
    fn check(&self) -> Result<(), String> {
        if self.version != 1 || !valid_name(&self.name) || !self.patch.check() {
            return Err("Invalid or unsupported Forge rig".into());
        }
        self.files.check()?;
        if self.patch.ix(NAM) == 1 && self.files.capture == Capture::None {
            return Err("Missing neural capture".into());
        }
        for i in 0..2 {
            if self.patch.ix(IR_A + i) == 7 && self.files.ir[i].is_none() {
                return Err("Missing cabinet IR".into());
            }
        }
        Ok(())
    }
    fn read(file: &Path) -> Result<Self, String> {
        let data = crate::files::read_limited(file, LIMIT)?;
        let r: Self = serde_json::from_slice(&data).map_err(|_| "Invalid Forge rig file")?;
        r.check()?;
        Ok(r)
    }
    fn write(&self, file: &Path, replace: bool) -> Result<(), String> {
        self.check()?;
        let bytes = serde_json::to_vec(self).map_err(|_| "Unable to encode rig")?;
        if bytes.len() > LIMIT {
            return Err("Rig exceeds 12 MiB".into());
        }
        let dir = file.parent().ok_or("Invalid rig destination")?;
        fs::create_dir_all(dir).map_err(|_| "Cannot create rig folder")?;
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let tmp = dir.join(format!(
            ".forge-{}-{}.tmp",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let mut out = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|_| "Cannot create rig file")?;
        let result = (|| -> std::io::Result<()> {
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            if replace {
                fs::rename(&tmp, file)
            } else {
                fs::hard_link(&tmp, file)
            }
        })();
        if !replace || result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "Name already taken".into()
            } else {
                "Cannot write rig file".into()
            }
        })
    }
}
#[derive(Default, Clone)]
pub(super) struct Shelf {
    pub open: bool,
    name: String,
    query: String,
    chosen: Option<(String, Patch, Assets)>,
    items: Vec<String>,
    archived: bool,
    confirm: Option<String>,
    other: Option<(Patch, Assets)>,
    side: bool,
}
impl Shelf {
    fn dir(&self) -> PathBuf {
        if self.archived {
            home().join("Archive")
        } else {
            home()
        }
    }
    fn refresh(&mut self) {
        self.confirm = None;
        self.items = fs::read_dir(self.dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                if !entry.file_type().ok()?.is_file() {
                    return None;
                }
                let name = entry.file_name().into_string().ok()?;
                let n = name.strip_prefix("Rig - ")?.strip_suffix(".nforge")?;
                valid_name(n).then(|| n.to_owned())
            })
            .collect();
        self.items.sort_by_key(|x| x.to_lowercase());
    }
    fn swap(&mut self, p: &mut Patch, f: &mut Assets) {
        let current = (*p, f.clone());
        if let Some((patch, files)) = self.other.replace(current) {
            *p = patch;
            *f = files;
        }
        self.side = !self.side;
    }
    fn load(
        &mut self,
        file: &Path,
        p: &mut Patch,
        f: &mut Assets,
        local: bool,
    ) -> Result<(), String> {
        let r = Rig::read(file)?;
        *p = r.patch;
        *f = r.files;
        self.name = r.name.clone();
        self.chosen = Some((r.name, *p, f.clone()));
        self.confirm = None;
        self.open = !local;
        Ok(())
    }
    fn snapshot(&self, p: Patch, f: &Assets) -> Rig {
        Rig {
            version: 1,
            name: self.name.trim().to_string(),
            patch: p,
            files: f.clone(),
        }
    }
    fn save(&mut self, p: Patch, f: &Assets) -> Result<(), String> {
        let r = self.snapshot(p, f);
        let file = target(&home(), &r.name)?;
        let exists = file.exists();
        if exists && self.confirm.as_ref() != Some(&r.name) {
            self.confirm = Some(r.name);
            return Err("Name in use · click Replace to overwrite".into());
        }
        r.write(&file, exists)?;
        self.chosen = Some((r.name.clone(), p, f.clone()));
        self.name = r.name;
        self.archived = false;
        self.query.clear();
        self.refresh();
        Ok(())
    }
    fn archive(&mut self, n: &str) -> Result<(), String> {
        let from = target(&self.dir(), n)?;
        let to = target(
            &if self.archived {
                home()
            } else {
                home().join("Archive")
            },
            n,
        )?;
        fs::create_dir_all(to.parent().unwrap()).map_err(|_| "Cannot open archive")?;
        fs::hard_link(&from, &to).map_err(|_| "Cannot move rig · check for a duplicate name")?;
        fs::remove_file(from).map_err(|_| "Copied rig, original still in place")?;
        self.refresh();
        Ok(())
    }
}
pub(super) fn title(ui: &mut Ui, s: &mut State, p: &mut Patch, f: &mut Assets) {
    let shelf = &mut s.shelf;
    let show = shelf.chosen.as_ref().filter(|(_, a, b)| a == p && b == f);
    let base = &factory()[p.ix(0)];
    let (tag, name) = if let Some((n, _, _)) = show {
        ("PERSONAL RIG".into(), n.as_str())
    } else {
        (base.genre.to_uppercase(), base.name)
    };
    left(ui, 300., 68., &tag, 10.5, MUTED);
    let clip = rect(ui, 299., 76., 247., 28.);
    let g = ui.painter().with_clip_rect(clip);
    let t = g.layout_no_wrap(name.into(), FontId::proportional(20.5), TEXT);
    if t.size().x > clip.width() {
        ui.interact(clip, ui.id().with("rig-title"), Sense::hover())
            .on_hover_text(name);
    }
    g.galley(clip.left_center() - vec2(0., t.size().y / 2.), t, TEXT);
    if button(
        ui,
        550.,
        66.,
        81.,
        28.,
        if shelf.open { "Back" } else { "My rigs" },
        shelf.open,
    )
    .clicked()
    {
        shelf.open = !shelf.open;
        if shelf.open {
            shelf.refresh();
            if shelf.name.is_empty() {
                shelf.name = base.name.to_owned()
            }
        }
        s.message.clear();
    }
    let ab = if shelf.other.is_none() {
        "A/B"
    } else if shelf.side {
        "B → A"
    } else {
        "A → B"
    };
    if button(ui, 637., 66., 60., 28., ab, shelf.side)
        .on_hover_text("First click copies A to B. Edit either side, then switch to compare.")
        .clicked()
    {
        let new = shelf.other.is_none();
        shelf.swap(p, f);
        if new {
            s.notify("A stored · edit B, then switch back to compare")
        }
    }
}
pub(super) fn draw_rigs(ui: &mut Ui, p: &mut Patch, f: &mut Assets, s: &mut State) {
    let available = s.files_available();
    let v = &mut s.shelf;
    let mut result: Option<Result<&str, String>> = None;
    left(ui, 0., 15., "My rigs", 19., TEXT);
    if button(ui, 401., 0., 106., 28., "Import…", false).clicked() {
        if !available {
            result = Some(Err("Host connection required".into()))
        } else if let Some(file) = pick_file(EXT) {
            result = Some(
                v.load(&file, p, f, false)
                    .map(|_| "Loaded · Save rig to add it to My rigs"),
            )
        }
    }
    if button(ui, 514., 0., 108., 28., "Export…", false).clicked() {
        #[cfg(windows)]
        {
            let rig = v.snapshot(*p, f);
            if let Err(e) = rig.check() {
                result = Some(Err(e))
            } else if let Some(file) = rfd::FileDialog::new()
                .add_filter("Noctave Forge rig", &[EXT])
                .set_file_name(format!("{}.nforge", rig.name))
                .save_file()
            {
                result = Some(
                    if file
                        .extension()
                        .is_some_and(|v| v.eq_ignore_ascii_case(EXT))
                    {
                        rig.write(&file, true).map(|_| "Rig exported")
                    } else {
                        Err("Use the .nforge extension".into())
                    },
                )
            }
        }
    }
    if button(ui, 629., 0., 121., 28., "Reset A/B", false)
        .on_hover_text("Keep current tone as A and discard the comparison copy")
        .clicked()
    {
        v.other = None;
        v.side = false;
        result = Some(Ok("Current tone kept as A"));
    }
    rack(ui, 42., 92.);
    left(ui, 32., 65., "CURRENT TONE", 11., ACC);
    if ui
        .put(
            rect(ui, 32., 84., 400., 29.),
            TextEdit::singleline(&mut v.name)
                .char_limit(42)
                .hint_text("Name your rig"),
        )
        .changed()
    {
        v.confirm = None
    }
    let overwrite = v.confirm.is_some();
    if button(
        ui,
        445.,
        84.,
        110.,
        29.,
        if overwrite { "Replace" } else { "Save rig" },
        true,
    )
    .clicked()
    {
        result = Some(v.save(*p, f).map(|_| "Personal rig saved"))
    }
    if button(ui, 570., 84., 145., 29., "Use preset name", false).clicked() {
        v.name = factory()[p.ix(0)].name.into();
        v.confirm = None;
    }
    if button(ui, 0., 149., 94., 27., "Library", !v.archived).clicked() {
        v.archived = false;
        v.refresh()
    }
    if button(ui, 100., 149., 94., 27., "Archive", v.archived).clicked() {
        v.archived = true;
        v.refresh()
    }
    ui.put(
        rect(ui, 207., 149., 417., 27.),
        TextEdit::singleline(&mut v.query).hint_text("Find a rig"),
    );
    if button(ui, 634., 149., 116., 27., "Refresh", false).clicked() {
        v.refresh()
    }
    rule(ui, 0., 187., 750.);
    let mut list = child(ui, 0., 194., 750., 211.);
    let query = v.query.to_lowercase();
    let mut action = None;
    let rows: Vec<_> = v
        .items
        .iter()
        .filter(|n| n.to_lowercase().contains(&query))
        .collect();
    if rows.is_empty() {
        center(
            ui,
            375.,
            283.,
            if v.archived {
                "No archived rigs here"
            } else {
                "Save a tone above or import a .nforge file"
            },
            14.,
            MUTED,
        );
    }
    ScrollArea::vertical()
        .id_salt(("rig-list", v.archived, &query))
        .max_height(211.)
        .show_rows(&mut list, 36., rows.len(), |ui, range| {
            for i in range {
                let n = rows[i];
                ui.push_id(n, |ui| {
                    ui.horizontal(|ui| {
                        let title = if n.chars().count() > 32 {
                            format!("{}…", n.chars().take(31).collect::<String>())
                        } else {
                            n.clone()
                        };
                        let current = v
                            .chosen
                            .as_ref()
                            .is_some_and(|(name, a, b)| name == n && a == p && b == f);
                        if ui
                            .add_sized([568., 33.], Button::new(title).selected(current).truncate())
                            .on_hover_text(format!("Load {n}"))
                            .clicked()
                        {
                            action = Some((n.clone(), true))
                        }
                        if ui
                            .add_sized(
                                [132., 33.],
                                Button::new(if v.archived { "Restore" } else { "Archive" }),
                            )
                            .clicked()
                        {
                            action = Some((n.clone(), false))
                        }
                    })
                });
            }
        });
    if let Some((n, load)) = action {
        result = Some(if load {
            if !available {
                Err("Host connection required".into())
            } else {
                target(&v.dir(), &n)
                    .and_then(|file| v.load(&file, p, f, true))
                    .map(|_| "Rig loaded")
            }
        } else {
            v.archive(&n).map(|_| "Rig moved")
        });
    }
    left(
        ui,
        0.,
        425.,
        "Export includes the loaded IR and NAM files. Only share files you can redistribute.",
        12.,
        MUTED,
    );
    if let Some(r) = result {
        match r {
            Ok(msg) => s.notify(msg),
            Err(e) => s.notify(e),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_rig_roundtrip_and_rejected_load_leave_original_untouched() {
        let dir = std::env::temp_dir().join(format!("forge-portable-test-{}", std::process::id()));
        let file = target(&dir, "Gitar 01").unwrap();
        let mut files = Assets::default();
        files.ir[0] = Some(crate::tests::sample_ir());
        files.capture = Capture::Driven;
        let mut p = factory()[321].patch;
        p.put(IR_A, 7.);
        p.put(NAM, 1.);
        let original = Rig {
            version: 1,
            name: "Gitar 01".into(),
            patch: p,
            files: files.clone(),
        };
        original.write(&file, false).unwrap();
        assert!(original.write(&file, false).is_err());
        assert_eq!(Rig::read(&file).unwrap(), original);
        for bad in ["..", "", r"..\escape", "con:temp", "folder/file"] {
            assert!(target(&dir, bad).is_err());
        }
        let mut v = Shelf::default();
        v.swap(&mut p, &mut files);
        p.put(2, 11.);
        files = Assets::default();
        v.swap(&mut p, &mut files);
        assert_eq!((p, &files), (original.patch, &original.files));
        v.swap(&mut p, &mut files);
        assert_eq!(p.v(2), 11.);
        fs::write(&file, b"{}").unwrap();
        assert!(v.load(&file, &mut p, &mut files, true).is_err());
        assert_eq!(p.v(2), 11.);
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
