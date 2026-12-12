#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use crate::{
    favorites::{self, Favorites},
    patch::{P, PARAMS, PRESETS, Patch},
    profile::{self, EDITOR_CLASS as CLASS, EDITOR_GROUPS, EDITOR_SUBTITLE, FIELDS},
    vst::{EditorState, NAME},
};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_void},
    ptr,
    rc::Rc,
};
use vst3::{Class, ComPtr, ComWrapper, Steinberg::*};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleHandleExW,
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETCUEBANNER, EM_SETSEL, ODS_COMBOBOXEDIT, ODS_SELECTED},
        Input::KeyboardAndMouse::{
            GetCapture, GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE, VK_RETURN,
        },
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const WIDTH: i32 = 784;
const HEIGHT: i32 = 514;
const PRESET_LIST: i32 = 10;
const FAVORITES_FILTER: i32 = 11;
const PRESET_SEARCH: i32 = 12;
const PRESET_CATEGORY: i32 = 13;
const SHOW_PRESET_SEARCH: bool = PRESETS.len() >= 50;
const FIRST_PARAM: i32 = 1000;
const COMMIT: u32 = WM_APP + 1;
const CANCEL_EDIT: u32 = WM_APP + 2;
const WHITE: u32 = 0x00ff_ffff;
const CANVAS: u32 = 0x00fa_f7f5;
const BORDER: u32 = 0x00f0_e8e2;
const PRIMARY: u32 = 0x002a_170f;
const MUTED: u32 = 0x008b_7464;
const BLUE: u32 = 0x00e6_8416;
const BLUE_SOFT: u32 = 0x00ff_f4eb;
const BLUE_EDGE: u32 = 0x00fd_c593;
const MANROPE: &[u8] = include_bytes!("../../assets/fonts/Manrope-Regular.ttf");

pub(crate) struct Field {
    parameter: P,
    label: &'static str,
    x: i32,
    y: i32,
    width: i32,
    xy: Option<P>,
    pad: Option<i32>,
    captions: &'static [[&'static str; 16]],
    electronic: &'static [[&'static str; 16]],
}

pub(crate) const fn field(parameter: P, label: &'static str, x: i32, y: i32, width: i32) -> Field {
    Field {
        parameter,
        label,
        x,
        y,
        width,
        xy: None,
        pad: None,
        captions: &[],
        electronic: &[],
    }
}

#[allow(dead_code)]
pub(crate) const fn xy(x: P, y: P) -> Field {
    Field {
        xy: Some(y),
        ..field(x, "", 275, 166, 164)
    }
}

#[allow(dead_code)]
pub(crate) const fn pad(
    parameter: P,
    label: &'static str,
    index: i32,
    captions: &'static [[&'static str; 16]],
    electronic: &'static [[&'static str; 16]],
) -> Field {
    Field {
        pad: Some(index),
        captions,
        electronic,
        ..field(
            parameter,
            label,
            269 + index % 4 * 123,
            159 + (3 - index / 4) * 51,
            114,
        )
    }
}

#[allow(dead_code)]
pub(crate) const fn loop_pad(parameter: P) -> Field {
    Field {
        pad: Some(16),
        ..field(parameter, "Hold loop", 544, 72, 97)
    }
}

// A new pad bank is prepended to the existing programs. Keep favorite IDs stable.
fn recorded_count() -> usize {
    FIELDS
        .iter()
        .find(|f| f.pad.is_some())
        .map_or(0, |f| f.captions.len())
}
fn electronic_count() -> usize {
    FIELDS
        .iter()
        .find(|f| f.pad.is_some())
        .map_or(0, |f| f.electronic.len())
}
fn favorite_id(index: usize) -> usize {
    let e = electronic_count();
    let r = recorded_count();
    if index < e {
        PRESETS.len() - e + index
    } else if index < e + r {
        PRESETS.len() - e - r + index - e
    } else {
        index - e - r
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

fn module() -> HINSTANCE {
    let mut module = ptr::null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            wndproc as *const u16,
            &mut module,
        );
    }
    module
}

struct Fonts {
    resource: HANDLE,
    body: HFONT,
    label: HFONT,
    bold: HFONT,
    title: HFONT,
    white: HBRUSH,
}

impl Fonts {
    unsafe fn new() -> Self {
        let mut count = 0;
        let resource = AddFontMemResourceEx(
            MANROPE.as_ptr().cast(),
            MANROPE.len() as u32,
            ptr::null(),
            &raw mut count,
        );
        let font = |height, weight| {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide("Manrope").as_ptr(),
            )
        };
        Self {
            resource,
            body: font(-14, 400),
            label: font(-12, 400),
            bold: font(-15, 650),
            title: font(-24, 700),
            white: CreateSolidBrush(WHITE),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for object in [self.body, self.label, self.bold, self.title, self.white] {
                DeleteObject(object);
            }
            if !self.resource.is_null() {
                RemoveFontMemResourceEx(self.resource);
            }
        }
    }
}

struct Window {
    model: Rc<EditorState>,
    hwnd: Cell<HWND>,
    shown: Cell<Option<Patch>>,
    favorites: RefCell<Favorites>,
    filtered: RefCell<Vec<usize>>,
    fonts: Fonts,
}

impl Window {
    unsafe fn child(&self, class: &str, id: i32, style: u32, bounds: RECT) -> HWND {
        let hwnd = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            self.hwnd.get(),
            id as usize as HMENU,
            module(),
            ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, WM_SETFONT, self.fonts.body as usize, 1);
        }
        hwnd
    }

    unsafe fn build(&self) {
        let filter = self.child(
            "BUTTON",
            FAVORITES_FILTER,
            BS_AUTOCHECKBOX as u32,
            rect(30, 115, 158, 23),
        );
        SetWindowTextW(filter, wide("Favorites only").as_ptr());
        let list_bounds = if SHOW_PRESET_SEARCH {
            let search = self.child(
                "EDIT",
                PRESET_SEARCH,
                WS_BORDER | ES_AUTOHSCROLL as u32,
                rect(29, 143, 195, 26),
            );
            SendMessageW(
                search,
                EM_SETCUEBANNER,
                0,
                wide("Search presets").as_ptr() as isize,
            );
            let category = self.child(
                "COMBOBOX",
                PRESET_CATEGORY,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
                rect(29, 174, 195, 207),
            );
            let mut categories: Vec<_> = PRESETS.iter().map(|preset| preset.category).collect();
            categories.sort_unstable();
            categories.dedup();
            let live = recorded_count();
            if live > 0 {
                categories.insert(0, "Recorded kits");
            }
            let e = electronic_count();
            if e > 0 {
                categories.insert(0, "Electronic kits");
            }
            let program = self.model.patch.get().plain(P::Program) as usize;
            for label in std::iter::once("All categories").chain(categories) {
                SendMessageW(category, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
            }
            SendMessageW(
                category,
                CB_SETCURSEL,
                if program < e {
                    1
                } else if program < e + live {
                    1 + usize::from(e > 0)
                } else {
                    0
                },
                0,
            );
            rect(29, 208, 195, 274)
        } else {
            rect(29, 144, 195, 338)
        };
        let list = self.child(
            "LISTBOX",
            PRESET_LIST,
            WS_BORDER
                | WS_VSCROLL
                | LBS_OWNERDRAWFIXED as u32
                | LBS_HASSTRINGS as u32
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32,
            list_bounds,
        );
        SendMessageW(list, LB_SETITEMHEIGHT, 0, 23);
        SetWindowSubclass(list, Some(favorites::preset_list), 1, 0);
        self.filter_presets();
        for field in FIELDS.iter().filter(|f| f.pad.is_none() && f.xy.is_none()) {
            let id = FIRST_PARAM + field.parameter as i32;
            let choices = profile::choices(field.parameter);
            if choices.is_empty() {
                let hwnd = self.child(
                    "EDIT",
                    id,
                    ES_AUTOHSCROLL as u32,
                    rect(field.x + 6, field.y + 23, field.width - 12, 18),
                );
                SetWindowSubclass(hwnd, Some(edit), 1, 0);
            } else {
                let hwnd = self.child(
                    "COMBOBOX",
                    id,
                    (CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32 | WS_VSCROLL,
                    rect(field.x, field.y + 19, field.width, 215),
                );
                if SHOW_PRESET_SEARCH {
                    SendMessageW(hwnd, CB_SETDROPPEDWIDTH, field.width.max(165) as usize, 0);
                }
                for choice in choices {
                    SendMessageW(hwnd, CB_ADDSTRING, 0, wide(choice).as_ptr() as isize);
                }
                SendMessageW(hwnd, CB_SETITEMHEIGHT, usize::MAX, 17);
                SendMessageW(hwnd, CB_SETITEMHEIGHT, 0, 22);
            }
        }
        self.sync();
        SetTimer(self.hwnd.get(), 1, 80, None);
    }

    unsafe fn filter_presets(&self) {
        let hwnd = self.hwnd.get();
        let list = GetDlgItem(hwnd, PRESET_LIST);
        let checked = SendMessageW(GetDlgItem(hwnd, FAVORITES_FILTER), BM_GETCHECK, 0, 0) != 0;
        let (query, category) = if SHOW_PRESET_SEARCH {
            let text = |id| {
                let mut buf = [0; 128];
                let count =
                    GetWindowTextW(GetDlgItem(hwnd, id), buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16_lossy(&buf[..count.max(0) as usize])
            };
            let combo = GetDlgItem(hwnd, PRESET_CATEGORY);
            let category =
                (SendMessageW(combo, CB_GETCURSEL, 0, 0) > 0).then(|| text(PRESET_CATEGORY));
            (text(PRESET_SEARCH).trim().to_lowercase(), category)
        } else {
            (String::new(), None)
        };
        let filtered: Vec<_> = {
            let favorites = self.favorites.borrow();
            (0..PRESETS.len())
                .filter(|&index| !checked || favorites.contains(favorite_id(index)))
                .filter(|&index| {
                    let preset = &PRESETS[index];
                    category.as_deref().is_none_or(|filter| {
                        preset.category == filter
                            || (filter == "Electronic kits" && index < electronic_count())
                            || (filter == "Recorded kits"
                                && (electronic_count()..electronic_count() + recorded_count())
                                    .contains(&index))
                    }) && (query.is_empty()
                        || preset.name.to_lowercase().contains(&query)
                        || preset.category.to_lowercase().contains(&query))
                })
                .collect()
        };
        let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for &index in &filtered {
            SendMessageW(
                list,
                LB_ADDSTRING,
                0,
                wide(PRESETS[index].name).as_ptr() as isize,
            );
        }
        let last = filtered.len().saturating_sub(1);
        *self.filtered.borrow_mut() = filtered;
        self.select_program(self.model.patch.get());
        SendMessageW(list, LB_SETTOPINDEX, top.min(last), 0);
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        InvalidateRect(list, ptr::null(), 0);
        InvalidateRect(hwnd, ptr::null(), 0);
    }

    unsafe fn select_program(&self, patch: Patch) {
        let index = patch.plain(P::Program) as usize;
        let row = self
            .filtered
            .borrow()
            .iter()
            .position(|&id| id == index)
            .unwrap_or(usize::MAX);
        SendMessageW(
            GetDlgItem(self.hwnd.get(), PRESET_LIST),
            LB_SETCURSEL,
            row,
            0,
        );
    }

    unsafe fn sync(&self) {
        let changed = self.favorites.borrow_mut().refresh();
        if changed {
            self.filter_presets();
        }
        let patch = self.model.patch.get();
        let previous = self.shown.replace(Some(patch));
        if previous == Some(patch) {
            return;
        }
        if previous.is_none_or(|past| past.unit(P::Program) != patch.unit(P::Program)) {
            self.select_program(patch);
        }
        for field in FIELDS.iter().filter(|f| f.pad.is_none() && f.xy.is_none()) {
            let hwnd = GetDlgItem(self.hwnd.get(), FIRST_PARAM + field.parameter as i32);
            if hwnd != GetFocus()
                && previous
                    .is_none_or(|past| past.unit(field.parameter) != patch.unit(field.parameter))
            {
                if profile::choices(field.parameter).is_empty() {
                    self.rewrite(hwnd, field.parameter as usize);
                } else {
                    SendMessageW(hwnd, CB_SETCURSEL, patch.plain(field.parameter) as usize, 0);
                }
            }
        }
        InvalidateRect(self.hwnd.get(), ptr::null(), 0);
    }

    unsafe fn rewrite(&self, hwnd: HWND, id: usize) {
        let value = PARAMS[id].display(self.model.patch.get().0[id]);
        SetWindowTextW(hwnd, wide(&value).as_ptr());
    }

    unsafe fn commit(&self, hwnd: HWND, id: usize) {
        let mut input = [0u16; 96];
        let count = GetWindowTextW(hwnd, input.as_mut_ptr(), input.len() as i32).max(0) as usize;
        if let Some(normalized) = PARAMS[id].parse(&String::from_utf16_lossy(&input[..count])) {
            self.model.edit(id, normalized);
        }
        self.rewrite(hwnd, id);
        self.sync();
    }

    unsafe fn paint(&self, dc: HDC) {
        fill(dc, rect(0, 0, WIDTH, HEIGHT), CANVAS);
        fill(dc, rect(0, 0, WIDTH, 65), WHITE);
        fill(dc, rect(0, 64, WIDTH, 1), BORDER);
        let header_controls = FIELDS
            .iter()
            .filter(|field| field.y < 65)
            .map(|field| field.x)
            .min();
        let title_width = header_controls.map_or(300, |x| (x - 32).max(300));
        draw_text(
            dc,
            self.fonts.title,
            NAME,
            rect(20, 7, title_width, 32),
            PRIMARY,
        );
        draw_text(
            dc,
            self.fonts.label,
            EDITOR_SUBTITLE,
            rect(22, 39, 300, 19),
            MUTED,
        );
        let program = self.model.patch.get().plain(P::Program) as usize;
        let preset = &PRESETS[program];
        draw_text(
            dc,
            self.fonts.title,
            preset.name,
            rect(
                255,
                76,
                if FIELDS.iter().any(|f| f.pad == Some(16)) {
                    280
                } else {
                    360
                },
                35,
            ),
            PRIMARY,
        );
        card(dc, rect(649, 82, 118, 25), BLUE_SOFT, BLUE_EDGE);
        draw_text(
            dc,
            self.fonts.label,
            preset.category,
            rect(660, 83, 106, 23),
            BLUE,
        );
        card(dc, rect(15, 76, 224, 421), WHITE, BORDER);
        draw_text(
            dc,
            self.fonts.bold,
            "Factory Presets",
            rect(29, 89, 143, 23),
            PRIMARY,
        );
        draw_text(
            dc,
            self.fonts.label,
            &self.filtered.borrow().len().to_string(),
            rect(198, 89, 26, 23),
            MUTED,
        );
        if let Some(f) = FIELDS.iter().find(|f| f.xy.is_some()) {
            card(dc, rect(255, 126, 204, 237), WHITE, BORDER);
            card(dc, rect(465, 126, 303, 237), WHITE, BORDER);
            card(dc, rect(255, 372, 513, 128), WHITE, BORDER);
            let patch = self.model.patch.get();
            let x = patch.unit(f.parameter);
            let y = patch.unit(f.xy.unwrap());
            draw_text(
                dc,
                self.fonts.bold,
                "Blend",
                rect(269, 133, 65, 22),
                PRIMARY,
            );
            draw_text(
                dc,
                self.fonts.label,
                &format!("X {:.0}   Y {:.0}", 100. * x, 100. * y),
                rect(348, 133, 103, 22),
                BLUE,
            );
            let w = f.width;
            card(
                dc,
                rect(f.x - 8, f.y - 8, w + 17, w + 17),
                BLUE_SOFT,
                BLUE_EDGE,
            );
            for n in 1..4 {
                fill(dc, rect(f.x + n * w / 4, f.y, 1, w), BORDER);
                fill(dc, rect(f.x, f.y + n * w / 4, w, 1), BORDER);
            }
            for (i, l) in ["A", "B", "C", "D"].iter().enumerate() {
                draw_text(
                    dc,
                    self.fonts.bold,
                    l,
                    rect(
                        f.x + (i as i32 % 2) * (w - 12),
                        f.y + (i as i32 / 2) * (w - 18),
                        15,
                        18,
                    ),
                    MUTED,
                )
            }
            let (cx, cy) = (
                f.x + (w as f32 * x).round() as i32,
                f.y + (w as f32 * y).round() as i32,
            );
            fill(dc, rect(cx, f.y, 1, w), BLUE_EDGE);
            fill(dc, rect(f.x, cy, w, 1), BLUE_EDGE);
            card(dc, rect(cx - 7, cy - 7, 15, 15), BLUE, WHITE);
            draw_text(
                dc,
                self.fonts.label,
                "Drag to blend layers",
                rect(290, 340, 165, 19),
                MUTED,
            );
        } else if FIELDS.iter().any(|f| f.pad.is_some()) {
            card(dc, rect(255, 126, 513, 237), WHITE, BORDER);
            card(dc, rect(255, 372, 513, 128), WHITE, BORDER);
            draw_text(
                dc,
                self.fonts.bold,
                EDITOR_GROUPS[0],
                rect(271, 132, 445, 22),
                PRIMARY,
            );
            draw_text(
                dc,
                self.fonts.bold,
                EDITOR_GROUPS[2],
                rect(271, 375, 445, 20),
                PRIMARY,
            );
            for f in &FIELDS {
                let Some(index) = f.pad else { continue };
                let active = GetCapture() == self.hwnd.get()
                    && PARAMS[f.parameter as usize].plain(self.model.patch.get().unit(f.parameter))
                        as i32
                        == index + 1;
                let color = match index {
                    0 | 2 | 3 => BLUE,
                    6 | 10 | 15 => 0x00948000,
                    12..=14 => 0x00d95578,
                    _ => MUTED,
                };
                card(
                    dc,
                    rect(f.x, f.y, f.width, 44),
                    if active { color } else { CANVAS },
                    if active { color } else { BORDER },
                );
                fill(
                    dc,
                    rect(f.x + 5, f.y + 10, 3, 24),
                    if active { WHITE } else { color },
                );
                draw_text(
                    dc,
                    self.fonts.bold,
                    f.electronic
                        .get(program)
                        .or_else(|| f.captions.get(program.wrapping_sub(f.electronic.len())))
                        .map_or(f.label, |row| {
                            row.get(index as usize).copied().unwrap_or(f.label)
                        }),
                    rect(f.x + 13, f.y + 3, 99, 21),
                    if active { WHITE } else { PRIMARY },
                );
                draw_text(
                    dc,
                    self.fonts.label,
                    &format!("MIDI {}", if index == 16 { 60 } else { 36 + index }),
                    rect(f.x + 13, f.y + 22, 95, 19),
                    if active { WHITE } else { MUTED },
                );
            }
        } else {
            for (y, title) in [126, 250, 374].into_iter().zip(EDITOR_GROUPS) {
                card(dc, rect(255, y, 513, 111), WHITE, BORDER);
                draw_text(
                    dc,
                    self.fonts.bold,
                    title,
                    rect(271, y + 10, 380, 21),
                    PRIMARY,
                );
            }
        }
        for field in FIELDS.iter().filter(|f| f.pad.is_none() && f.xy.is_none()) {
            let control = GetDlgItem(self.hwnd.get(), FIRST_PARAM + field.parameter as i32);
            draw_text(
                dc,
                self.fonts.label,
                field.label,
                rect(field.x, field.y, field.width, 17),
                MUTED,
            );
            let border = if control == GetFocus() {
                BLUE_EDGE
            } else {
                BORDER
            };
            card(
                dc,
                rect(field.x, field.y + 19, field.width, 26),
                WHITE,
                border,
            );
        }
    }
}

unsafe fn fill(dc: HDC, area: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &area, brush);
    DeleteObject(brush);
}

unsafe fn card(dc: HDC, r: RECT, fill: u32, edge: u32) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, edge);
    let old = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, 14, 14);
    SelectObject(dc, old);
    SelectObject(dc, old_pen);
    DeleteObject(brush);
    DeleteObject(pen);
}

unsafe fn draw_text(dc: HDC, font: HFONT, text: &str, mut area: RECT, color: u32) {
    let previous = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(text).as_ptr(),
        -1,
        &mut area,
        DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, previous);
}

unsafe extern "system" fn edit(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let parent = GetParent(hwnd);
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        InvalidateRect(parent, ptr::null(), 0);
    }
    if msg == WM_KEYDOWN && (wp == VK_RETURN as usize || wp == VK_ESCAPE as usize) {
        let message = if wp == VK_RETURN as usize {
            COMMIT
        } else {
            CANCEL_EDIT
        };
        SendMessageW(parent, message, GetDlgCtrlID(hwnd) as usize, hwnd as isize);
        SendMessageW(hwnd, EM_SETSEL, 0, -1);
        return 0;
    }
    if msg == WM_CHAR && (wp == VK_RETURN as usize || wp == VK_ESCAPE as usize) {
        return 0;
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let settings = &*(lp as *const CREATESTRUCTW);
        let window = &*(settings.lpCreateParams as *const Window);
        window.hwnd.set(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, settings.lpCreateParams as isize);
        return 1;
    }
    let Some(window) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_NCDESTROY => {
            KillTimer(hwnd, 1);
            window.hwnd.set(ptr::null_mut());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER => window.sync(),
        WM_MOUSEMOVE if GetCapture() == hwnd => {
            if let Some(f) = FIELDS.iter().find(|f| f.xy.is_some()) {
                let norm = |d: i32| (d as f32 / f.width as f32).clamp(0., 1.);
                window
                    .model
                    .edit(f.parameter as usize, norm(lp as i16 as i32 - f.x));
                window
                    .model
                    .edit(f.xy.unwrap() as usize, norm((lp >> 16) as i16 as i32 - f.y));
                window.sync();
                return 0;
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x = lp as i16 as i32;
            let y = (lp >> 16) as i16 as i32;
            for f in &FIELDS {
                if f.xy.is_some()
                    && (f.x - 8..=f.x + f.width + 8).contains(&x)
                    && (f.y - 8..=f.y + f.width + 8).contains(&y)
                {
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                    SendMessageW(hwnd, WM_MOUSEMOVE, wp, lp);
                    return 0;
                }
                if let Some(index) = f.pad
                    && (f.x..f.x + f.width).contains(&x)
                    && (f.y..f.y + 44).contains(&y)
                {
                    SetCapture(hwnd);
                    let id = f.parameter as usize;
                    window
                        .model
                        .edit(id, PARAMS[id].normalized((index + 1) as f32));
                    window.sync();
                    return 0;
                }
            }
        }
        WM_LBUTTONUP if GetCapture() == hwnd => {
            ReleaseCapture();
        }
        WM_CAPTURECHANGED => {
            if let Some(f) = FIELDS.iter().find(|f| f.pad.is_some()) {
                window.model.edit(f.parameter as usize, 0.);
                window.sync();
            }
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let back = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, WIDTH, HEIGHT);
            if !back.is_null() && !bitmap.is_null() {
                let before = SelectObject(back, bitmap);
                window.paint(back);
                BitBlt(dc, 0, 0, WIDTH, HEIGHT, back, 0, 0, SRCCOPY);
                SelectObject(back, before);
            } else {
                window.paint(dc);
            }
            DeleteObject(bitmap);
            DeleteDC(back);
            EndPaint(hwnd, &paint);
        }
        WM_PRINTCLIENT => window.paint(wp as HDC),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            SetTextColor(wp as HDC, PRIMARY);
            SetBkColor(wp as HDC, WHITE);
            return window.fonts.white as isize;
        }
        WM_DRAWITEM => {
            let draw = &*(lp as *const DRAWITEMSTRUCT);
            if draw.CtlID == PRESET_LIST as u32 {
                fill(draw.hDC, draw.rcItem, WHITE);
                if let Some(index) = window.filtered.borrow().get(draw.itemID as usize).copied() {
                    let preset = &PRESETS[index];
                    let row = draw.rcItem;
                    let selected = draw.itemState & ODS_SELECTED != 0;
                    if selected {
                        card(
                            draw.hDC,
                            rect(row.left + 2, row.top + 1, row.right - row.left - 4, 21),
                            BLUE_SOFT,
                            BLUE_EDGE,
                        );
                    }
                    draw_text(
                        draw.hDC,
                        window.fonts.body,
                        preset.name,
                        rect(row.left + 8, row.top, row.right - row.left - 35, 23),
                        if selected { BLUE } else { PRIMARY },
                    );
                    favorites::draw_star(
                        draw.hDC,
                        row,
                        window.favorites.borrow().contains(favorite_id(index)),
                    );
                }
                return 1;
            }
            if let Some(field) = FIELDS
                .iter()
                .find(|field| draw.CtlID == FIRST_PARAM as u32 + field.parameter as u32)
                && let Some(label) = profile::choices(field.parameter).get(draw.itemID as usize)
            {
                let row = draw.rcItem;
                let selected =
                    draw.itemState & ODS_SELECTED != 0 && draw.itemState & ODS_COMBOBOXEDIT == 0;
                fill(draw.hDC, row, if selected { BLUE_SOFT } else { WHITE });
                draw_text(
                    draw.hDC,
                    window.fonts.body,
                    label,
                    rect(
                        row.left + 4,
                        row.top,
                        row.right - row.left - 5,
                        row.bottom - row.top,
                    ),
                    if selected { BLUE } else { PRIMARY },
                );
                return 1;
            }
        }
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let notification = (wp >> 16) as u32;
            if (id == FAVORITES_FILTER && notification == BN_CLICKED)
                || (id == PRESET_SEARCH && notification == EN_CHANGE)
                || (id == PRESET_CATEGORY && notification == CBN_SELCHANGE)
            {
                window.filter_presets();
            } else if id == PRESET_LIST && notification == LBN_SELCHANGE {
                let row = SendMessageW(lp as HWND, LB_GETCURSEL, 0, 0);
                let index = window.filtered.borrow().get(row as usize).copied();
                if let Some(index) = index {
                    let normalized = PARAMS[0].normalized(index as f32);
                    window.model.edit(0, normalized);
                    window.sync();
                }
            } else if (FIRST_PARAM..FIRST_PARAM + PARAMS.len() as i32).contains(&id) {
                let id = (id - FIRST_PARAM) as usize;
                if notification == EN_KILLFOCUS {
                    window.commit(lp as HWND, id);
                } else if notification == CBN_SELCHANGE {
                    let index = SendMessageW(lp as HWND, CB_GETCURSEL, 0, 0);
                    if index >= 0 {
                        window.model.edit(id, PARAMS[id].normalized(index as f32));
                        window.sync();
                    }
                }
            }
        }
        favorites::TOGGLE_STAR => {
            let index = window.filtered.borrow().get(wp).copied();
            if let Some(index) = index {
                let saved = window.favorites.borrow_mut().toggle(favorite_id(index));
                match saved {
                    Ok(()) => window.filter_presets(),
                    Err(error) => {
                        MessageBoxW(
                            hwnd,
                            wide(&error.to_string()).as_ptr(),
                            wide("Save favorite").as_ptr(),
                            MB_ICONWARNING,
                        );
                    }
                }
            }
        }
        COMMIT | CANCEL_EDIT
            if (FIRST_PARAM as usize..FIRST_PARAM as usize + PARAMS.len()).contains(&wp) =>
        {
            let id = wp - FIRST_PARAM as usize;
            if msg == COMMIT {
                window.commit(lp as HWND, id);
            } else {
                window.rewrite(lp as HWND, id);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

struct View {
    model: Rc<EditorState>,
    window: RefCell<Option<Box<Window>>>,
}

impl View {
    fn close(&self) {
        if let Some(window) = self.window.borrow_mut().take()
            && !window.hwnd.get().is_null()
        {
            unsafe { DestroyWindow(window.hwnd.get()) };
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.close();
    }
}

impl Class for View {
    type Interfaces = (IPlugView,);
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, kind: FIDString) -> tresult {
        if !kind.is_null() && CStr::from_ptr(kind) == c"HWND" {
            kResultOk
        } else {
            kResultFalse
        }
    }
    unsafe fn attached(&self, parent: *mut c_void, kind: FIDString) -> tresult {
        if parent.is_null()
            || self.isPlatformTypeSupported(kind) != kResultOk
            || self.window.borrow().is_some()
        {
            return kResultFalse;
        }
        let class = wide(CLASS);
        let instance = module();
        if instance.is_null() {
            return kResultFalse;
        }
        let mut spec = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&spec) == 0 && GetClassInfoExW(instance, class.as_ptr(), &mut spec) == 0
        {
            return kResultFalse;
        }
        let mut window = Box::new(Window {
            model: Rc::clone(&self.model),
            hwnd: Cell::new(ptr::null_mut()),
            shown: Cell::new(None),
            favorites: RefCell::new(Favorites::new(NAME)),
            filtered: RefCell::new(Vec::new()),
            fonts: Fonts::new(),
        });
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            wide(NAME).as_ptr(),
            WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            WIDTH,
            HEIGHT,
            parent as HWND,
            ptr::null_mut(),
            instance,
            (&mut *window as *mut Window).cast(),
        );
        if hwnd.is_null() {
            return kResultFalse;
        }
        window.build();
        ShowWindow(hwnd, SW_SHOW);
        *self.window.borrow_mut() = Some(window);
        kResultOk
    }
    unsafe fn removed(&self) -> tresult {
        self.close();
        kResultOk
    }
    unsafe fn onWheel(&self, _: f32) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyDown(&self, _: char16, _: i16, _: i16) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyUp(&self, _: char16, _: i16, _: i16) -> tresult {
        kResultFalse
    }
    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        let Some(size) = size.as_mut() else {
            return kInvalidArgument;
        };
        *size = ViewRect {
            left: 0,
            top: 0,
            right: WIDTH,
            bottom: HEIGHT,
        };
        kResultOk
    }
    unsafe fn onSize(&self, size: *mut ViewRect) -> tresult {
        if size
            .as_ref()
            .is_some_and(|size| size.right - size.left == WIDTH && size.bottom - size.top == HEIGHT)
        {
            kResultOk
        } else {
            kResultFalse
        }
    }
    unsafe fn onFocus(&self, _: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setFrame(&self, _: *mut IPlugFrame) -> tresult {
        kResultOk
    }
    unsafe fn canResize(&self) -> tresult {
        kResultFalse
    }
    unsafe fn checkSizeConstraint(&self, size: *mut ViewRect) -> tresult {
        let Some(size) = size.as_mut() else {
            return kInvalidArgument;
        };
        size.right = size.left + WIDTH;
        size.bottom = size.top + HEIGHT;
        kResultOk
    }
}

pub(crate) fn unregister() {
    unsafe { UnregisterClassW(wide(CLASS).as_ptr(), module()) };
}

pub(crate) fn create(model: Rc<EditorState>) -> *mut IPlugView {
    ComWrapper::new(View {
        model,
        window: RefCell::new(None),
    })
    .to_com_ptr::<IPlugView>()
    .map_or(ptr::null_mut(), ComPtr::into_raw)
}
