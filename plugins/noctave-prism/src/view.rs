//! Native child editor. The host owns the parent HWND and calls the view on
//! its UI thread. The audio processor never reads a window or locks its state.
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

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
        Controls::{DRAWITEMSTRUCT, EM_SETSEL, ODS_FOCUS, ODS_SELECTED},
        Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_ESCAPE, VK_RETURN},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

use crate::{
    favorites::{self, Favorites},
    params::{EDITIONS, P, PARAMS, Patch, ROUTES, Scale},
    presets::{CATEGORIES, COUNT, factory},
    synth::{display_wave, pulse_phase},
    vst::{EditorState, NAME},
};

const WIDTH: i32 = 1050;
const HEIGHT: i32 = 664;
const BASE: usize = 1000;
const SEARCH: usize = 10;
const CATEGORY: usize = 11;
const PRESETS: usize = 12;
const PREVIOUS: usize = 13;
const NEXT: usize = 14;
const FAVORITES_FILTER: usize = 15;
const TAB: usize = 20;
const EDITION: usize = 30;
const TONE_PAGE: usize = 3;
const GLOBAL_PAGE: usize = 4;
const COMMIT: u32 = WM_APP + 1;
const RESET_ENTRY: u32 = WM_APP + 2;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const WHITE: u32 = rgb(255, 255, 255);
const CANVAS: u32 = rgb(245, 247, 250);
const SUBTLE: u32 = rgb(248, 250, 252);
const BORDER: u32 = rgb(226, 232, 240);
const TEXT: u32 = rgb(15, 23, 42);
const MUTED: u32 = rgb(100, 116, 139);
const BLUE: u32 = rgb(22, 132, 230);
const BLUE_SOFT: u32 = rgb(235, 244, 255);
const BLUE_BORDER: u32 = rgb(147, 197, 253);
const CYAN: u32 = rgb(14, 165, 233);

static MANROPE: &[u8] = include_bytes!("../../../assets/fonts/Manrope-Regular.ttf");

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

#[derive(Clone, Copy)]
struct Field {
    id: P,
    page: usize,
    bounds: RECT,
    label: &'static str,
    hwnd: HWND,
}

struct Fonts {
    resource: HANDLE,
    normal: HFONT,
    small: HFONT,
    bold: HFONT,
    large: HFONT,
    white: HBRUSH,
}

impl Fonts {
    unsafe fn new() -> Self {
        let mut count = 0u32;
        let resource = AddFontMemResourceEx(
            MANROPE.as_ptr().cast(),
            MANROPE.len() as u32,
            ptr::null(),
            &raw mut count,
        );
        let font = |height: i32, weight| {
            CreateFontW(
                -height,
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
                w("Manrope").as_ptr(),
            )
        };
        Self {
            resource,
            normal: font(14, 400),
            small: font(12, 400),
            bold: font(15, 650),
            large: font(24, 700),
            white: CreateSolidBrush(WHITE),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for object in [self.normal, self.small, self.bold, self.large, self.white] {
                if !object.is_null() {
                    DeleteObject(object);
                }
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
    page: Cell<usize>,
    fields: RefCell<Vec<Field>>,
    presets: Cell<HWND>,
    search: Cell<HWND>,
    category: Cell<HWND>,
    filter: RefCell<Vec<usize>>,
    favorites: RefCell<Favorites>,
    shown: Cell<Option<Patch>>,
    updating: Cell<bool>,
    fonts: Fonts,
    instance: HINSTANCE,
}

impl Window {
    unsafe fn child(&self, class: &str, title: &str, id: usize, style: u32, bounds: RECT) -> HWND {
        let hwnd = CreateWindowExW(
            0,
            w(class).as_ptr(),
            w(title).as_ptr(),
            WS_CHILD | WS_TABSTOP | style,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            self.hwnd.get(),
            id as HMENU,
            self.instance,
            ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, WM_SETFONT, self.fonts.normal as usize, 1);
        }
        hwnd
    }

    unsafe fn button(&self, title: &str, id: usize, bounds: RECT) {
        self.child(
            "BUTTON",
            title,
            id,
            WS_VISIBLE | BS_OWNERDRAW as u32,
            bounds,
        );
    }

    unsafe fn combo(
        &self,
        id: usize,
        options: impl IntoIterator<Item = &'static str>,
        bounds: RECT,
    ) -> HWND {
        let hwnd = self.child(
            "COMBOBOX",
            "",
            id,
            WS_VSCROLL | CBS_DROPDOWNLIST as u32 | CBS_HASSTRINGS as u32,
            bounds,
        );
        for option in options {
            SendMessageW(hwnd, CB_ADDSTRING, 0, w(option).as_ptr() as isize);
        }
        SendMessageW(hwnd, CB_SETITEMHEIGHT, usize::MAX, 20);
        SetWindowSubclass(hwnd, Some(combo_handler), 1, 0);
        hwnd
    }

    unsafe fn field(&self, page: usize, id: P, label: &'static str, x: i32, y: i32, width: i32) {
        let parameter = &PARAMS[id as usize];
        let hwnd = if let Scale::List(options) = parameter.scale {
            self.combo(
                BASE + id as usize,
                options.iter().copied(),
                rect(x, y + 19, width, 240),
            )
        } else {
            let hwnd = self.child(
                "EDIT",
                "",
                BASE + id as usize,
                ES_AUTOHSCROLL as u32,
                rect(x + 6, y + 23, width - 12, 18),
            );
            SetWindowSubclass(hwnd, Some(edit_handler), 1, 0);
            hwnd
        };
        if hwnd.is_null() {
            return;
        }
        self.fields.borrow_mut().push(Field {
            id,
            page,
            bounds: rect(x, y, width, 17),
            label,
            hwnd,
        });
    }

    unsafe fn grid(
        &self,
        page: usize,
        x: i32,
        y: i32,
        width: i32,
        cols: usize,
        specs: &[(P, &'static str)],
    ) {
        let gap = 10;
        let field_width = (width - (cols as i32 - 1) * gap) / cols as i32;
        for (i, &(id, label)) in specs.iter().enumerate() {
            self.field(
                page,
                id,
                label,
                x + (i % cols) as i32 * (field_width + gap),
                y + (i / cols) as i32 * 53,
                field_width,
            );
        }
    }

    unsafe fn build(&self) {
        let search = self.child(
            "EDIT",
            "",
            SEARCH,
            WS_VISIBLE | ES_AUTOHSCROLL as u32,
            rect(37, 124, 214, 19),
        );
        self.search.set(search);
        SetWindowSubclass(search, Some(edit_handler), 1, 0);
        let category = self.combo(
            CATEGORY,
            std::iter::once("All categories").chain(CATEGORIES.iter().copied()),
            rect(30, 157, 228, 255),
        );
        self.category.set(category);
        SendMessageW(category, CB_SETCURSEL, 0, 0);
        ShowWindow(category, SW_SHOW);
        self.child(
            "BUTTON",
            "Favorites only",
            FAVORITES_FILTER,
            WS_VISIBLE | BS_AUTOCHECKBOX as u32,
            rect(32, 188, 220, 21),
        );
        self.presets.set(self.child(
            "LISTBOX",
            "",
            PRESETS,
            WS_VISIBLE
                | WS_BORDER
                | WS_VSCROLL
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32
                | LBS_OWNERDRAWFIXED as u32
                | LBS_HASSTRINGS as u32,
            rect(30, 213, 228, 376),
        ));
        SetWindowSubclass(self.presets.get(), Some(favorites::preset_list), 1, 0);
        SendMessageW(self.presets.get(), LB_SETITEMHEIGHT, 0, 22);
        self.button("Previous", PREVIOUS, rect(30, 603, 108, 28));
        self.button("Next", NEXT, rect(150, 603, 108, 28));
        for (i, (page, title)) in [
            (0, "Sound"),
            (TONE_PAGE, "Tone"),
            (1, "Motion"),
            (2, "Space"),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(title, TAB + page, rect(326 + i as i32 * 100, 15, 92, 34));
        }
        for (i, title) in EDITIONS.into_iter().enumerate() {
            self.button(title, EDITION + i, rect(636 + i as i32 * 67, 80, 62, 27));
        }
        self.field(GLOBAL_PAGE, P::Output, "Output", 903, 7, 123);

        self.field(0, P::TableA, "Wavetable", 302, 157, 156);
        self.field(0, P::TableB, "Wavetable", 680, 157, 156);
        self.grid(
            0,
            302,
            276,
            340,
            4,
            &[
                (P::MorphA, "Position"),
                (P::LevelA, "Level"),
                (P::SemiA, "Pitch"),
                (P::FineA, "Fine"),
            ],
        );
        self.grid(
            0,
            680,
            276,
            340,
            4,
            &[
                (P::MorphB, "Position"),
                (P::LevelB, "Level"),
                (P::SemiB, "Pitch"),
                (P::FineB, "Fine"),
            ],
        );
        self.grid(
            0,
            302,
            393,
            340,
            3,
            &[
                (P::Unison, "Unison"),
                (P::Detune, "Detune"),
                (P::Width, "Stereo Spread"),
                (P::Sub, "Sub Level"),
                (P::Noise, "Noise"),
                (P::WarpAmount, "Warp Depth"),
            ],
        );
        self.field(0, P::Warp, "Warp", 302, 506, 195);
        self.field(0, P::Filter, "Mode", 680, 393, 98);
        self.field(0, P::Cutoff, "Cutoff", 786, 393, 84);
        self.field(0, P::Resonance, "Resonance", 878, 393, 70);
        self.field(0, P::FilterDrive, "Drive", 956, 393, 64);
        self.grid(
            0,
            680,
            501,
            340,
            4,
            &[
                (P::Attack, "Attack"),
                (P::Decay, "Decay"),
                (P::Sustain, "Sustain"),
                (P::Release, "Release"),
            ],
        );

        self.grid(
            TONE_PAGE,
            302,
            163,
            340,
            3,
            &[
                (P::SubShape, "Sub Shape"),
                (P::PhaseRandom, "Random Phase"),
                (P::PulseWarp, "A Pulse Warp"),
            ],
        );
        self.grid(
            TONE_PAGE,
            680,
            163,
            340,
            3,
            &[
                (P::ToneShape, "Model"),
                (P::ToneCenter, "Center"),
                (P::ToneMix, "Mix"),
            ],
        );
        self.grid(
            TONE_PAGE,
            302,
            328,
            340,
            3,
            &[
                (P::KeyTrack, "Filter Key Track"),
                (P::FilterEnvelope, "Filter Env"),
                (P::PitchEnvelope, "Pitch Env"),
            ],
        );

        self.grid(
            1,
            302,
            160,
            341,
            4,
            &[
                (P::ModAttack, "Attack"),
                (P::ModDecay, "Decay"),
                (P::ModSustain, "Sustain"),
                (P::ModRelease, "Release"),
            ],
        );
        self.grid(
            1,
            302,
            244,
            341,
            2,
            &[(P::Macro1, "Macro 1"), (P::Macro2, "Macro 2")],
        );
        self.grid(
            1,
            680,
            166,
            340,
            3,
            &[
                (P::Lfo1Shape, "Shape"),
                (P::Lfo1Rate, "Rate"),
                (P::Lfo1Clock, "Clock"),
            ],
        );
        self.grid(
            1,
            680,
            242,
            340,
            3,
            &[
                (P::Lfo2Shape, "Shape"),
                (P::Lfo2Rate, "Rate"),
                (P::Lfo2Clock, "Clock"),
            ],
        );
        for (i, [src, dst, depth]) in ROUTES.into_iter().enumerate() {
            let y = 376 + i as i32 * 59;
            self.field(1, src, if i == 0 { "Source" } else { "" }, 330, y, 217);
            self.field(1, dst, if i == 0 { "Destination" } else { "" }, 565, y, 217);
            self.field(1, depth, if i == 0 { "Depth" } else { "" }, 800, y, 168);
        }
        self.grid(
            2,
            302,
            160,
            340,
            3,
            &[
                (P::Delay, "Mix"),
                (P::DelayTime, "Division"),
                (P::Feedback, "Feedback"),
            ],
        );
        self.grid(
            2,
            680,
            160,
            340,
            2,
            &[
                (P::Space, "Mix"),
                (P::Room, "Size"),
                (P::ReverbDamping, "Damping"),
                (P::ReverbDiffusion, "Diffusion"),
            ],
        );
        self.field(2, P::Chorus, "Mix", 302, 318, 155);
        self.grid(
            2,
            680,
            366,
            340,
            2,
            &[(P::StereoWidth, "Width"), (P::BassMono, "Bass Mono")],
        );
        self.set_page(0);
        self.filter_bank();
        self.sync();
        SetTimer(self.hwnd.get(), 1, 80, None);
    }

    unsafe fn set_page(&self, page: usize) {
        self.page.set(page);
        let fields = self.fields.borrow().clone();
        for field in fields {
            ShowWindow(
                field.hwnd,
                if field.page == page || field.page == GLOBAL_PAGE {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
        }
        RedrawWindow(
            self.hwnd.get(),
            ptr::null(),
            ptr::null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }

    unsafe fn filter_bank(&self) {
        let list = self.presets.get();
        self.updating.set(true);
        let search = read_text(self.search.get()).trim().to_lowercase();
        let selection = SendMessageW(self.category.get(), CB_GETCURSEL, 0, 0).max(0) as usize;
        let only_favorites = SendMessageW(
            GetDlgItem(self.hwnd.get(), FAVORITES_FILTER as i32),
            BM_GETCHECK,
            0,
            0,
        ) != 0;
        let favorites = self.favorites.borrow();
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        let mut matching: Vec<_> = factory()
            .iter()
            .enumerate()
            .filter(|(index, preset)| {
                (selection == 0 || preset.category + 1 == selection)
                    && (search.is_empty() || preset.name.to_lowercase().contains(&search))
                    && (!only_favorites || favorites.contains(*index))
            })
            .map(|(index, _)| index)
            .collect();
        drop(favorites);
        matching.sort_unstable_by_key(|&index| {
            let preset = &factory()[index];
            (preset.category, preset.name)
        });
        for &index in &matching {
            SendMessageW(
                list,
                LB_ADDSTRING,
                0,
                w(factory()[index].name).as_ptr() as isize,
            );
        }
        *self.filter.borrow_mut() = matching;
        self.selection();
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        InvalidateRect(list, ptr::null(), 1);
        self.updating.set(false);
        InvalidateRect(self.hwnd.get(), ptr::null(), 0);
    }

    unsafe fn selection(&self) {
        let index = self.model.patch.get().get(P::Preset) as usize;
        let row = self
            .filter
            .borrow()
            .iter()
            .position(|&i| i == index)
            .unwrap_or(usize::MAX);
        SendMessageW(self.presets.get(), LB_SETCURSEL, row, 0);
    }

    unsafe fn select_preset(&self, index: usize) {
        self.select_choice(P::Preset, index);
    }

    unsafe fn select_choice(&self, param: P, index: usize) {
        self.model.edit(
            param as usize,
            PARAMS[param as usize].normalized(index as f32),
        );
        self.sync();
    }

    unsafe fn commit(&self, id: usize, child: HWND) {
        let Some(parameter) = PARAMS.get(id) else {
            return;
        };
        let value = if matches!(parameter.scale, Scale::List(_)) {
            let selected = SendMessageW(child, CB_GETCURSEL, 0, 0);
            (selected >= 0).then(|| parameter.normalized(selected as f32))
        } else {
            parameter.parse(&read_text(child))
        };
        if let Some(value) = value {
            self.model.edit(id, value);
        }
        self.rewrite(id, child);
        self.sync();
    }

    unsafe fn rewrite(&self, id: usize, child: HWND) {
        let parameter = &PARAMS[id];
        let value = self.model.patch.get().0[id];
        if matches!(parameter.scale, Scale::List(_)) {
            SendMessageW(child, CB_SETCURSEL, parameter.plain(value) as usize, 0);
        } else {
            SetWindowTextW(child, w(&parameter.display(value)).as_ptr());
        }
    }

    unsafe fn sync(&self) {
        let favorites_changed = self.favorites.borrow_mut().refresh();
        if favorites_changed {
            self.refresh_favorites();
        }
        let patch = self.model.patch.get();
        let before = self.shown.replace(Some(patch));
        if before == Some(patch) {
            return;
        }
        self.updating.set(true);
        let focus = GetFocus();
        let fields = self.fields.borrow().clone();
        for field in fields {
            let id = field.id as usize;
            if field.hwnd != focus && before.is_none_or(|before| before.0[id] != patch.0[id]) {
                self.rewrite(id, field.hwnd);
            }
        }
        if before.is_none_or(|p| p.get(P::Preset) != patch.get(P::Preset)) {
            self.selection();
        }
        if before.is_none_or(|p| p.get(P::Edition) != patch.get(P::Edition)) {
            for id in EDITION..EDITION + EDITIONS.len() {
                InvalidateRect(GetDlgItem(self.hwnd.get(), id as i32), ptr::null(), 0);
            }
        }
        self.updating.set(false);
        InvalidateRect(self.hwnd.get(), ptr::null(), 0);
    }

    unsafe fn refresh_favorites(&self) {
        let list = self.presets.get();
        let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
        self.filter_bank();
        let last = self.filter.borrow().len().saturating_sub(1);
        SendMessageW(list, LB_SETTOPINDEX, top.min(last), 0);
    }

    unsafe fn paint(&self, dc: HDC) {
        fill(dc, rect(0, 0, WIDTH, HEIGHT), CANVAS);
        fill(dc, rect(0, 0, WIDTH, 65), WHITE);
        fill(dc, rect(0, 64, WIDTH, 1), BORDER);
        text(dc, self.fonts.large, NAME, 20, 8, 260, 32, TEXT);
        text(
            dc,
            self.fonts.small,
            "Wavetable Synth",
            22,
            40,
            220,
            17,
            MUTED,
        );
        card(dc, rect(16, 76, 256, 571), WHITE, BORDER);
        text(
            dc,
            self.fonts.bold,
            "Factory Presets",
            30,
            88,
            176,
            21,
            TEXT,
        );
        let count = format!("{} / {COUNT}", self.filter.borrow().len());
        text(dc, self.fonts.small, &count, 207, 89, 57, 20, MUTED);
        card(dc, rect(30, 118, 228, 30), WHITE, BORDER);

        let patch = self.model.patch.get();
        let preset = &factory()[patch.get(P::Preset) as usize];
        text(dc, self.fonts.large, preset.name, 287, 77, 340, 34, TEXT);
        card(dc, rect(914, 82, 112, 24), BLUE_SOFT, BLUE_BORDER);
        text(
            dc,
            self.fonts.small,
            CATEGORIES[preset.category],
            926,
            84,
            96,
            20,
            BLUE,
        );
        match self.page.get() {
            0 => {
                self.section(dc, "Oscillator A", 286, 123, 369, 211);
                self.section(dc, "Oscillator B", 664, 123, 369, 211);
                wave(
                    dc,
                    rect(302, 211, 340, 56),
                    patch.get(P::TableA) as usize,
                    patch.unit(P::MorphA),
                    0.5 + patch.get(P::PulseWarp) * 0.0032,
                    BLUE,
                );
                wave(
                    dc,
                    rect(680, 211, 340, 56),
                    patch.get(P::TableB) as usize,
                    patch.unit(P::MorphB),
                    0.5,
                    CYAN,
                );
                self.section(dc, "Voice & Warp", 286, 351, 369, 296);
                self.section(dc, "Filter & Envelope", 664, 351, 369, 296);
                text(dc, self.fonts.bold, "Amplitude", 680, 467, 300, 20, TEXT);
                draw_envelope(
                    dc,
                    rect(680, 558, 340, 67),
                    [
                        patch.unit(P::Attack),
                        patch.unit(P::Decay),
                        patch.unit(P::Sustain),
                        patch.unit(P::Release),
                    ],
                );
            }
            1 => {
                self.section(dc, "Mod Envelope", 286, 123, 369, 193);
                self.section(dc, "Low-Frequency Oscillators", 664, 123, 369, 193);
                text(dc, self.fonts.bold, "Macros", 302, 220, 332, 18, TEXT);
                text(dc, self.fonts.bold, "LFO 2", 680, 216, 330, 20, TEXT);
                self.section(dc, "Modulation Matrix", 286, 331, 747, 316);
                for i in 0..4 {
                    text(
                        dc,
                        self.fonts.small,
                        &(i + 1).to_string(),
                        303,
                        398 + i * 59,
                        24,
                        23,
                        BLUE,
                    );
                }
            }
            TONE_PAGE => {
                self.section(dc, "Oscillator Shape", 286, 123, 369, 150);
                self.section(dc, "Harmonic Color", 664, 123, 369, 150);
                self.section(dc, "Pitch & Filter Tracking", 286, 288, 369, 155);
                text(
                    dc,
                    self.fonts.small,
                    "Pulse Warp bends oscillator A's cycle.",
                    302,
                    222,
                    335,
                    19,
                    MUTED,
                );
                text(
                    dc,
                    self.fonts.small,
                    "Blend two resonant bands into the filter output.",
                    680,
                    222,
                    335,
                    19,
                    MUTED,
                );
                text(
                    dc,
                    self.fonts.small,
                    "Filter Env and Pitch Env follow the Mod Envelope.",
                    302,
                    388,
                    335,
                    19,
                    MUTED,
                );
            }
            _ => {
                self.section(dc, "Stereo Delay", 286, 123, 369, 137);
                self.section(dc, "Reverb", 664, 123, 369, 182);
                self.section(dc, "Chorus", 286, 280, 369, 127);
                self.section(dc, "Stereo Output", 664, 326, 369, 148);
                text(
                    dc,
                    self.fonts.small,
                    "Delay divisions follow the host tempo.",
                    302,
                    221,
                    336,
                    19,
                    MUTED,
                );
                text(
                    dc,
                    self.fonts.small,
                    "Bass Mono centers low frequencies.",
                    680,
                    425,
                    336,
                    19,
                    MUTED,
                );
            }
        }
        for field in self
            .fields
            .borrow()
            .iter()
            .filter(|f| f.page == self.page.get() || f.page == GLOBAL_PAGE)
        {
            let bounds = field.bounds;
            text(
                dc,
                self.fonts.small,
                field.label,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                17,
                MUTED,
            );
            if !matches!(PARAMS[field.id as usize].scale, Scale::List(_)) {
                card(
                    dc,
                    rect(bounds.left, bounds.top + 19, bounds.right - bounds.left, 26),
                    WHITE,
                    if field.hwnd == GetFocus() {
                        BLUE_BORDER
                    } else {
                        BORDER
                    },
                );
            }
        }
    }

    unsafe fn section(&self, dc: HDC, title: &str, x: i32, y: i32, width: i32, height: i32) {
        card(dc, rect(x, y, width, height), WHITE, BORDER);
        text(
            dc,
            self.fonts.bold,
            title,
            x + 16,
            y + 10,
            width - 32,
            20,
            TEXT,
        );
    }
}

unsafe fn read_text(hwnd: HWND) -> String {
    let mut data = [0u16; 160];
    let length = GetWindowTextW(hwnd, data.as_mut_ptr(), data.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&data[..length])
}

unsafe fn fill(dc: HDC, bounds: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &bounds, brush);
    DeleteObject(brush);
}

unsafe fn card(dc: HDC, r: RECT, color: u32, stroke: u32) {
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, stroke);
    let before_brush = SelectObject(dc, brush);
    let before_pen = SelectObject(dc, pen);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, 15, 15);
    SelectObject(dc, before_brush);
    SelectObject(dc, before_pen);
    DeleteObject(brush);
    DeleteObject(pen);
}

#[allow(clippy::too_many_arguments)]
unsafe fn text(
    dc: HDC,
    font: HFONT,
    value: &str,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: u32,
) {
    let before = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        w(value).as_ptr(),
        -1,
        &mut rect(x, y, width, height),
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, before);
}

unsafe fn trace(dc: HDC, points: &[POINT], color: u32, width: i32) {
    let pen = CreatePen(PS_SOLID, width, color);
    let before = SelectObject(dc, pen);
    Polyline(dc, points.as_ptr(), points.len() as i32);
    SelectObject(dc, before);
    DeleteObject(pen);
}

unsafe fn wave(dc: HDC, r: RECT, table: usize, position: f32, pivot: f32, color: u32) {
    card(dc, r, SUBTLE, BORDER);
    let center = (r.top + r.bottom) / 2;
    trace(
        dc,
        &[
            POINT {
                x: r.left + 6,
                y: center,
            },
            POINT {
                x: r.right - 6,
                y: center,
            },
        ],
        BORDER,
        1,
    );
    let points: [POINT; 192] = std::array::from_fn(|i| {
        let p = i as f32 / 191.0;
        POINT {
            x: r.left + 6 + (p * (r.right - r.left - 12) as f32) as i32,
            y: center
                - (display_wave(table, position, pulse_phase(p, pivot))
                    * (r.bottom - r.top - 12) as f32
                    * 0.5) as i32,
        }
    });
    trace(dc, &points, color, 2);
}

unsafe fn draw_envelope(dc: HDC, r: RECT, [a, d, s, release]: [f32; 4]) {
    card(dc, r, SUBTLE, BORDER);
    let bottom = r.bottom - 7;
    let attack = r.left + 11 + (a * 80.0) as i32;
    let decay = attack + 20 + (d * 70.0) as i32;
    let sustain = bottom - (s * (r.bottom - r.top - 17) as f32) as i32;
    let end = r.right - 8;
    let hold = (end - 22 - (release * 74.0) as i32).max(decay + 6);
    trace(
        dc,
        &[
            POINT {
                x: r.left + 8,
                y: bottom,
            },
            POINT {
                x: attack,
                y: r.top + 8,
            },
            POINT {
                x: decay,
                y: sustain,
            },
            POINT {
                x: hold,
                y: sustain,
            },
            POINT { x: end, y: bottom },
        ],
        BLUE,
        2,
    );
}

unsafe extern "system" fn edit_handler(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _ref: usize,
) -> LRESULT {
    let id = GetDlgCtrlID(hwnd) as usize;
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        InvalidateRect(GetParent(hwnd), ptr::null(), 0);
        InvalidateRect(hwnd, ptr::null(), 0);
    }
    if id == SEARCH {
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        if msg == WM_PAINT && GetFocus() != hwnd && GetWindowTextLengthW(hwnd) == 0 {
            let dc = GetDC(hwnd);
            if !dc.is_null() {
                let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
                text(dc, font, "Search presets", 1, 0, 212, 19, MUTED);
                ReleaseDC(hwnd, dc);
            }
        }
        return result;
    }
    if msg == WM_KEYDOWN && (wp == VK_RETURN as usize || wp == VK_ESCAPE as usize) {
        let parent = GetParent(hwnd);
        SendMessageW(
            parent,
            if wp == VK_RETURN as usize {
                COMMIT
            } else {
                RESET_ENTRY
            },
            id,
            hwnd as LPARAM,
        );
        SendMessageW(hwnd, EM_SETSEL, 0, -1);
        return 0;
    }
    if msg == WM_CHAR && (wp == VK_RETURN as usize || wp == VK_ESCAPE as usize) {
        return 0;
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe fn draw_combo(hwnd: HWND, dc: HDC) {
    let mut bounds = RECT::default();
    GetClientRect(hwnd, &mut bounds);
    if bounds.right < 24 {
        return;
    }
    let focused = GetFocus() == hwnd;
    card(
        dc,
        bounds,
        WHITE,
        if focused { BLUE_BORDER } else { BORDER },
    );
    let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
    text(
        dc,
        font,
        &read_text(hwnd),
        6,
        0,
        bounds.right - 25,
        bounds.bottom,
        TEXT,
    );
    let x = bounds.right - 13;
    let y = bounds.bottom / 2;
    trace(
        dc,
        &[
            POINT { x: x - 3, y: y - 1 },
            POINT { x, y: y + 2 },
            POINT { x: x + 3, y: y - 1 },
        ],
        MUTED,
        1,
    );
}

unsafe extern "system" fn combo_handler(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _ref: usize,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            draw_combo(hwnd, dc);
            EndPaint(hwnd, &paint);
            0
        }
        WM_PRINTCLIENT => {
            draw_combo(hwnd, wp as HDC);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let create = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        let view = &*(create.lpCreateParams as *const Window);
        view.hwnd.set(hwnd);
        return 1;
    }
    let Some(view) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        WM_NCDESTROY => {
            KillTimer(hwnd, 1);
            view.hwnd.set(ptr::null_mut());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER => {
            view.sync();
            return 0;
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            return 0;
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let back = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, WIDTH, HEIGHT);
            if !back.is_null() && !bitmap.is_null() {
                let before = SelectObject(back, bitmap);
                view.paint(back);
                BitBlt(dc, 0, 0, WIDTH, HEIGHT, back, 0, 0, SRCCOPY);
                SelectObject(back, before);
            } else {
                view.paint(dc);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !back.is_null() {
                DeleteDC(back);
            }
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_PRINTCLIENT => {
            view.paint(wp as HDC);
            return 0;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            SetTextColor(wp as HDC, TEXT);
            SetBkColor(wp as HDC, WHITE);
            return view.fonts.white as LRESULT;
        }
        WM_DRAWITEM => {
            let draw = &*(lp as *const DRAWITEMSTRUCT);
            let id = draw.CtlID as usize;
            if id == PRESETS {
                fill(draw.hDC, draw.rcItem, WHITE);
                if let Some(&index) = view.filter.borrow().get(draw.itemID as usize) {
                    let row = draw.rcItem;
                    let selected = draw.itemState & ODS_SELECTED != 0;
                    if selected {
                        card(
                            draw.hDC,
                            rect(row.left + 2, row.top + 1, row.right - row.left - 4, 20),
                            BLUE_SOFT,
                            BLUE_BORDER,
                        );
                    }
                    text(
                        draw.hDC,
                        view.fonts.normal,
                        factory()[index].name,
                        row.left + 9,
                        row.top,
                        row.right - row.left - 36,
                        22,
                        if selected { BLUE } else { TEXT },
                    );
                    favorites::draw_star(draw.hDC, row, view.favorites.borrow().contains(index));
                }
                return 1;
            }
            if (TAB..=TAB + TONE_PAGE).contains(&id)
                || (EDITION..EDITION + EDITIONS.len()).contains(&id)
                || matches!(id, PREVIOUS | NEXT)
            {
                let active = id == TAB + view.page.get()
                    || id == EDITION + view.model.patch.get().get(P::Edition) as usize;
                card(
                    draw.hDC,
                    draw.rcItem,
                    if active { BLUE_SOFT } else { WHITE },
                    if active || draw.itemState & (ODS_SELECTED | ODS_FOCUS) != 0 {
                        BLUE_BORDER
                    } else {
                        BORDER
                    },
                );
                let title = read_text(draw.hwndItem);
                let previous = SelectObject(draw.hDC, view.fonts.normal);
                SetTextColor(draw.hDC, if active { BLUE } else { TEXT });
                SetBkMode(draw.hDC, TRANSPARENT as i32);
                DrawTextW(
                    draw.hDC,
                    w(&title).as_ptr(),
                    -1,
                    &mut { draw.rcItem },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                SelectObject(draw.hDC, previous);
                return 1;
            }
        }
        WM_COMMAND if !view.updating.get() => {
            let id = wp & 0xffff;
            let notification = (wp >> 16) as u32 & 0xffff;
            match id {
                SEARCH if notification == EN_CHANGE => view.filter_bank(),
                CATEGORY if notification == CBN_SELCHANGE => view.filter_bank(),
                FAVORITES_FILTER if notification == BN_CLICKED => view.filter_bank(),
                PRESETS if notification == LBN_SELCHANGE => {
                    let row = SendMessageW(view.presets.get(), LB_GETCURSEL, 0, 0);
                    let index = view.filter.borrow().get(row as usize).copied();
                    if let Some(index) = index {
                        view.select_preset(index);
                    }
                }
                PREVIOUS | NEXT if notification == BN_CLICKED => {
                    let current = view.model.patch.get().get(P::Preset) as usize;
                    let list = view.filter.borrow();
                    if !list.is_empty() {
                        let next = list
                            .iter()
                            .position(|&index| index == current)
                            .map_or(0, |i| {
                                if id == PREVIOUS {
                                    (i + list.len() - 1) % list.len()
                                } else {
                                    (i + 1) % list.len()
                                }
                            });
                        let index = list[next];
                        drop(list);
                        view.select_preset(index);
                    }
                }
                id if (TAB..=TAB + TONE_PAGE).contains(&id) && notification == BN_CLICKED => {
                    view.set_page(id - TAB);
                }
                id if (EDITION..EDITION + EDITIONS.len()).contains(&id)
                    && notification == BN_CLICKED =>
                {
                    view.select_choice(P::Edition, id - EDITION);
                }
                _ if id >= BASE
                    && (notification == EN_KILLFOCUS || notification == CBN_SELCHANGE) =>
                {
                    view.commit(id - BASE, lp as HWND)
                }
                _ => {}
            }
            return 0;
        }
        favorites::TOGGLE_STAR => {
            let index = view.filter.borrow().get(wp).copied();
            if let Some(index) = index {
                let saved = view.favorites.borrow_mut().toggle(index);
                match saved {
                    Ok(()) => view.refresh_favorites(),
                    Err(error) => {
                        MessageBoxW(
                            hwnd,
                            w(&error.to_string()).as_ptr(),
                            w("Save favorite").as_ptr(),
                            MB_ICONWARNING,
                        );
                    }
                }
            }
            return 0;
        }
        COMMIT if wp >= BASE && wp - BASE < PARAMS.len() => {
            view.commit(wp - BASE, lp as HWND);
            return 0;
        }
        RESET_ENTRY if wp >= BASE && wp - BASE < PARAMS.len() => {
            view.rewrite(wp - BASE, lp as HWND);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

const WINDOW_CLASS: &str = "NoctavePrismEditor";

unsafe fn module_instance() -> HINSTANCE {
    let mut instance = ptr::null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (wndproc as *const ()).cast(),
            &mut instance,
        );
    }
    instance
}

fn instance() -> Option<HINSTANCE> {
    unsafe {
        let instance = module_instance();
        if instance.is_null() {
            return None;
        }
        let name = w(WINDOW_CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..WNDCLASSW::default()
        };
        let mut previous = WNDCLASSW::default();
        (RegisterClassW(&class) != 0 || GetClassInfoW(instance, name.as_ptr(), &mut previous) != 0)
            .then_some(instance)
    }
}

pub(crate) fn unregister() {
    unsafe {
        let instance = module_instance();
        if !instance.is_null() {
            UnregisterClassW(w(WINDOW_CLASS).as_ptr(), instance);
        }
    }
}

struct View {
    model: Rc<EditorState>,
    window: RefCell<Option<Box<Window>>>,
}

impl View {
    fn close(&self) {
        let window = self.window.borrow_mut().take();
        if let Some(window) = window
            && !window.hwnd.get().is_null()
        {
            unsafe {
                DestroyWindow(window.hwnd.get());
            }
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
        let Some(instance) = instance() else {
            return kResultFalse;
        };
        let mut window = Box::new(Window {
            model: self.model.clone(),
            hwnd: Cell::new(ptr::null_mut()),
            page: Cell::new(0),
            fields: RefCell::new(Vec::new()),
            presets: Cell::new(ptr::null_mut()),
            search: Cell::new(ptr::null_mut()),
            category: Cell::new(ptr::null_mut()),
            filter: RefCell::new(Vec::new()),
            favorites: RefCell::new(Favorites::new(NAME)),
            shown: Cell::new(None),
            updating: Cell::new(false),
            fonts: Fonts::new(),
            instance,
        });
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            w(WINDOW_CLASS).as_ptr(),
            w(NAME).as_ptr(),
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
    unsafe fn onWheel(&self, _delta: f32) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyDown(&self, _key: char16, _code: i16, _mods: i16) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyUp(&self, _key: char16, _code: i16, _mods: i16) -> tresult {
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
        let Some(size) = size.as_ref() else {
            return kInvalidArgument;
        };
        if size.right - size.left != WIDTH || size.bottom - size.top != HEIGHT {
            return kResultFalse;
        }
        if let Some(window) = self.window.borrow().as_ref() {
            SetWindowPos(
                window.hwnd.get(),
                ptr::null_mut(),
                0,
                0,
                WIDTH,
                HEIGHT,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        kResultOk
    }
    unsafe fn onFocus(&self, _focus: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setFrame(&self, _frame: *mut IPlugFrame) -> tresult {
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

pub(crate) fn create(model: Rc<EditorState>) -> *mut IPlugView {
    ComWrapper::new(View {
        model,
        window: RefCell::new(None),
    })
    .to_com_ptr::<IPlugView>()
    .map_or(ptr::null_mut(), ComPtr::into_raw)
}
