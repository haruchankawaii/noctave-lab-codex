#![allow(unsafe_op_in_unsafe_fn)]

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Shell::DefSubclassProc, WindowsAndMessaging::*},
};

pub const TOGGLE_STAR: u32 = WM_APP + 16;
const STAR_WIDTH: i32 = 26;
static REVISION: AtomicU64 = AtomicU64::new(0);

pub struct Favorites {
    path: Option<PathBuf>,
    entries: BTreeSet<usize>,
    revision: u64,
}

impl Favorites {
    pub fn new(plugin: &str) -> Self {
        let dir = std::env::var_os("NOCTAVE_PRESET_FAVORITES_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(|path| PathBuf::from(path).join("NoctaveLab/Preset Favorites"))
            });
        let path = dir.map(|dir| dir.join(format!("{plugin}.txt")));
        let entries = path
            .as_deref()
            .and_then(|path| read(path).ok())
            .unwrap_or_default();
        Self {
            path,
            entries,
            revision: REVISION.load(Ordering::Acquire),
        }
    }

    pub fn contains(&self, index: usize) -> bool {
        self.entries.contains(&index)
    }

    pub fn refresh(&mut self) -> bool {
        let revision = REVISION.load(Ordering::Acquire);
        if self.revision == revision {
            return false;
        }
        self.revision = revision;
        if let Some(entries) = self.path.as_deref().and_then(|path| read(path).ok())
            && self.entries != entries
        {
            self.entries = entries;
            return true;
        }
        false
    }

    pub fn toggle(&mut self, index: usize) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("No preset preference folder"))?;
        fs::create_dir_all(path.parent().expect("favorite file has a parent"))?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.lock()?;
        let mut entries = read(path)?;
        if !entries.remove(&index) {
            entries.insert(index);
        }
        let pending = path.with_extension("tmp");
        {
            let mut output = File::create(&pending)?;
            for id in &entries {
                writeln!(output, "{id}")?;
            }
            output.sync_all()?;
        }
        fs::rename(pending, path)?;
        self.entries = entries;
        self.revision = REVISION.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(())
    }
}

fn read(path: &Path) -> io::Result<BTreeSet<usize>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

pub unsafe extern "system" fn preset_list(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP) {
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &mut bounds);
        let x = i32::from(lp as i16);
        if (bounds.right - STAR_WIDTH..bounds.right).contains(&x) {
            let hit = SendMessageW(hwnd, LB_ITEMFROMPOINT, 0, lp) as u32;
            let index = usize::from(hit as u16);
            let mut row = RECT::default();
            let y = i32::from((lp >> 16) as i16);
            if msg == WM_LBUTTONDOWN
                && hit >> 16 == 0
                && SendMessageW(hwnd, LB_GETITEMRECT, index, &mut row as *mut RECT as isize) != -1
                && (row.top..row.bottom).contains(&y)
            {
                SendMessageW(GetParent(hwnd), TOGGLE_STAR, index, hwnd as isize);
            }
            return 0;
        }
    } else if msg == WM_KEYDOWN && wp == usize::from(b'F') && lp & (1 << 30) == 0 {
        let row = SendMessageW(hwnd, LB_GETCURSEL, 0, 0);
        if row >= 0 {
            SendMessageW(GetParent(hwnd), TOGGLE_STAR, row as usize, hwnd as isize);
            return 0;
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

pub unsafe fn draw_star(dc: HDC, row: RECT, active: bool) {
    let x = row.right - STAR_WIDTH / 2;
    let y = (row.top + row.bottom) / 2;
    let points = [
        (0, -7),
        (2, -2),
        (7, -2),
        (3, 1),
        (4, 6),
        (0, 3),
        (-4, 6),
        (-3, 1),
        (-7, -2),
        (-2, -2),
    ]
    .map(|(dx, dy)| POINT {
        x: x + dx,
        y: y + dy,
    });
    let amber = 0x0012_a2e8;
    let pen = CreatePen(PS_SOLID, 1, if active { amber } else { 0x00a8_9380 });
    let brush = if active {
        CreateSolidBrush(amber)
    } else {
        GetStockObject(NULL_BRUSH)
    };
    let old_pen = SelectObject(dc, pen);
    let old_brush = SelectObject(dc, brush);
    Polygon(dc, points.as_ptr(), points.len() as i32);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    if active {
        DeleteObject(brush);
    }
    DeleteObject(pen);
}
