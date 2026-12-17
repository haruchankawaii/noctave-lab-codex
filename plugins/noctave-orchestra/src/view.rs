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
    UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

use crate::{
    editor::Panel,
    patch::{PARAMS, Patch},
    vst::{EditorState, NAME},
};
use egui::{self as e, Event, Pos2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_SHIFT,
};
const WIDTH: i32 = 1080;
const HEIGHT: i32 = 664;
fn w(x: &str) -> Vec<u16> {
    x.encode_utf16().chain([0]).collect()
}
#[derive(Default)]
struct Canvas {
    panel: Panel,
    ctx: e::Context,
    events: Vec<Event>,
    tex: std::collections::HashMap<e::TextureId, e::ColorImage>,
    pixels: Vec<u32>,
    mods: e::Modifiers,
}
impl Canvas {
    fn draw(&mut self, p: &mut Patch) {
        if self.pixels.is_empty() {
            let mut fonts = e::FontDefinitions::empty();
            fonts.font_data.insert(
                "Manrope".to_owned(),
                std::sync::Arc::new(e::FontData::from_static(include_bytes!(
                    "../../../assets/fonts/Manrope-Regular.ttf"
                ))),
            );
            for family in [e::FontFamily::Proportional, e::FontFamily::Monospace] {
                fonts.families.insert(family, vec!["Manrope".to_owned()]);
            }
            fonts.font_data.insert(
                "Caslon".to_owned(),
                std::sync::Arc::new(e::FontData::from_static(include_bytes!(
                    "../art/LibreCaslonText.ttf"
                ))),
            );
            fonts.families.insert(
                e::FontFamily::Name("Caslon".into()),
                vec!["Caslon".to_owned(), "Manrope".to_owned()],
            );
            self.ctx.set_fonts(fonts);
            crate::editor::style(&self.ctx);
        }
        let rect = e::Rect::from_min_size(Pos2::ZERO, e::vec2(WIDTH as f32, HEIGHT as f32));
        let out = self.ctx.run(
            e::RawInput {
                screen_rect: Some(rect),
                modifiers: self.mods,
                events: std::mem::take(&mut self.events),
                ..Default::default()
            },
            |ctx| {
                e::CentralPanel::default()
                    .frame(e::Frame::NONE)
                    .show(ctx, |ui| {
                        self.panel.draw(ui, p);
                    });
            },
        );
        for (id, d) in out.textures_delta.set {
            let e::ImageData::Color(img) = d.image;
            if let Some([x, y]) = d.pos {
                if let Some(t) = self.tex.get_mut(&id) {
                    let width = t.width();
                    for (i, row) in img.pixels.chunks(img.width()).enumerate() {
                        let index = (i + y) * width + x;
                        t.pixels[index..index + row.len()].copy_from_slice(row);
                    }
                }
            } else {
                self.tex.insert(id, (*img).clone());
            }
        }
        self.pixels.resize((WIDTH * HEIGHT) as usize, 0);
        self.pixels.fill(0xfffefb);
        let shapes = self.ctx.tessellate(out.shapes, 1.);
        #[cfg(test)]
        let mut area = 0.;
        for shape in shapes {
            let e::epaint::Primitive::Mesh(m) = shape.primitive else {
                continue;
            };
            let Some(tex) = self.tex.get(&m.texture_id) else {
                continue;
            };
            let clip = shape.clip_rect.intersect(rect);
            if m.indices.len() == 6
                && m.vertices.len() == 4
                && tex.size == [798, 238]
                && m.vertices.iter().all(|v| v.color == e::Color32::WHITE)
            {
                let bounds = m.calc_bounds();
                if bounds.size() == e::vec2(798., 238.) && clip.contains_rect(bounds) {
                    let start = bounds.min.y as usize * WIDTH as usize + bounds.min.x as usize;
                    for (y, row) in tex.pixels.as_chunks::<798>().0.iter().enumerate() {
                        let at = start + y * WIDTH as usize;
                        for (pixel, c) in self.pixels[at..at + 798].iter_mut().zip(row) {
                            *pixel = (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32;
                        }
                    }
                    continue;
                }
            }
            for tri in m.indices.as_chunks::<3>().0 {
                let [a, b, c] = [0, 1, 2].map(|i| m.vertices[tri[i] as usize]);
                let ab = b.pos - a.pos;
                let ac = c.pos - a.pos;
                let det = ab.x * ac.y - ab.y * ac.x;
                if !det.is_finite() || det.abs() < 1e-6 {
                    continue;
                }
                let min = a.pos.min(b.pos).min(c.pos).max(clip.min);
                let max = a.pos.max(b.pos).max(c.pos).min(clip.max);
                #[cfg(test)]
                {
                    area += (max.x - min.x).max(0.) * (max.y - min.y).max(0.);
                }
                let solid = a.uv == Pos2::ZERO
                    && b.uv == Pos2::ZERO
                    && c.uv == Pos2::ZERO
                    && a.color == b.color
                    && b.color == c.color
                    && a.color.a() == 255;
                let fill =
                    (a.color.r() as u32) << 16 | (a.color.g() as u32) << 8 | a.color.b() as u32;
                let x0 = min.x as usize;
                let x1 = max.x.ceil() as usize;
                if x0 >= x1 || min.y >= max.y {
                    continue;
                }
                // The solid centres of the page, panes and wide tracks dominate
                // coverage. Span-fill each scan line instead of shading pixels.
                if solid && (x1 - x0) as f32 * (max.y - min.y) > 4000. {
                    for y in min.y as usize..max.y.ceil() as usize {
                        let row = y as f32 + 0.5;
                        let mut lo = f32::INFINITY;
                        let mut hi = f32::NEG_INFINITY;
                        for (u, w) in [(a.pos, b.pos), (b.pos, c.pos), (c.pos, a.pos)] {
                            if (u.y <= row) != (w.y <= row) {
                                let x = u.x + (w.x - u.x) * (row - u.y) / (w.y - u.y);
                                lo = lo.min(x);
                                hi = hi.max(x);
                            }
                        }
                        let left = x0.max((lo - 0.5).ceil() as usize);
                        let right = x1.min((hi + 0.5).floor() as usize);
                        if left < right {
                            let base = y * WIDTH as usize;
                            self.pixels[base + left..base + right].fill(fill);
                        }
                    }
                    continue;
                }
                for y in min.y as usize..max.y.ceil() as usize {
                    for x in x0..x1 {
                        let ap = e::pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
                        let v = (ap.x * ac.y - ap.y * ac.x) / det;
                        let u = (ab.x * ap.y - ab.y * ap.x) / det;
                        let w = 1. - u - v;
                        if v < 0. || u < 0. || w < 0. {
                            continue;
                        }
                        if solid {
                            self.pixels[y * WIDTH as usize + x] = fill;
                            continue;
                        }
                        let uv = a.uv + (b.uv - a.uv) * v + (c.uv - a.uv) * u;
                        let tx = ((uv.x * tex.width() as f32) as usize).min(tex.width() - 1);
                        let ty = ((uv.y * tex.height() as f32) as usize).min(tex.height() - 1);
                        let texel = tex[(tx, ty)].to_array();
                        let rgba = |i: usize| {
                            ((a.color[i] as f32 * w + b.color[i] as f32 * v + c.color[i] as f32 * u)
                                .round() as u32
                                * texel[i] as u32)
                                / 255
                        };
                        let prev = self.pixels[y * WIDTH as usize + x];
                        let bg = 255 - rgba(3);
                        let channel = |i, shift: u32| {
                            (rgba(i) + ((prev >> shift) & 255u32) * bg / 255).min(255)
                        };
                        self.pixels[y * WIDTH as usize + x] =
                            channel(0, 16) << 16 | channel(1, 8) << 8 | channel(2, 0);
                    }
                }
            }
        }
        // Catch overdraw regressions such as degenerate control arcs.
        #[cfg(test)]
        assert!(area < 8_000_000., "Unexpected editor overdraw: {area}");
        for id in out.textures_delta.free {
            self.tex.remove(&id);
        }
    }
}
struct Window {
    model: Rc<EditorState>,
    hwnd: Cell<HWND>,
    canvas: RefCell<Canvas>,
    last: Cell<Option<Patch>>,
    dirty: Cell<u8>,
    poll: Cell<u32>,
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let obj = (*(lp as *const CREATESTRUCTW)).lpCreateParams as *const Window;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, obj as isize);
        (*obj).hwnd.set(hwnd);
        return 1;
    }
    let Some(view) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    if matches!(
        msg,
        WM_NCDESTROY | WM_KILLFOCUS | WM_CANCELMODE | WM_CAPTURECHANGED
    ) {
        view.model.stop_audition();
        if let Ok(mut canvas) = view.canvas.try_borrow_mut() {
            canvas.panel.disconnect_pointer();
        }
    }
    if matches!(msg, WM_CANCELMODE | WM_KILLFOCUS) || (msg == WM_CAPTURECHANGED && lp != 0) {
        if let Ok(mut canvas) = view.canvas.try_borrow_mut() {
            canvas.events.push(Event::PointerGone);
            canvas.events.push(Event::WindowFocused(false));
        }
        view.dirty.set(2);
    }
    if msg == WM_NCDESTROY {
        KillTimer(hwnd, 1);

        view.hwnd.set(ptr::null_mut());
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_TIMER {
        let tick = view.poll.get().wrapping_add(1);
        view.poll.set(tick);
        if (tick.is_multiple_of(20) || view.model.link.borrow().strong_count() > 0)
            && view.canvas.try_borrow_mut().is_ok_and(|mut c| {
                c.panel
                    .refresh(view.model.link.borrow().clone(), tick.is_multiple_of(20))
            })
        {
            view.dirty.set(2);
        }
        if view.dirty.get() > 0 || view.last.get() != Some(view.model.patch.get()) {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
        return 0;
    }
    if msg == WM_GETDLGCODE {
        return (DLGC_WANTALLKEYS | DLGC_WANTARROWS | DLGC_WANTCHARS) as isize;
    }
    if msg == WM_PAINT {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut patch = view.model.patch.get();

        let before = patch;
        if let Ok(mut canvas) = view.canvas.try_borrow_mut() {
            if view.last.get() != Some(patch) || view.dirty.get() > 0 {
                canvas
                    .panel
                    .refresh(view.model.link.borrow().clone(), false);
                canvas.draw(&mut patch);
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = WIDTH;
            info.bmiHeader.biHeight = -HEIGHT;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            SetDIBitsToDevice(
                dc,
                0,
                0,
                WIDTH as u32,
                HEIGHT as u32,
                0,
                0,
                0,
                HEIGHT as u32,
                canvas.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
        }
        EndPaint(hwnd, &paint);
        view.last.set(Some(patch));
        view.dirty.set(view.dirty.get().saturating_sub(1));
        if patch != before {
            // Apply selectors first. Loading a preset changes other parameters in
            // the processor. Avoid queuing the old knob values over the new sound.
            for id in 0..PARAMS.len() {
                if before.0[id] != patch.0[id] && view.model.patch.get().0[id] != patch.0[id] {
                    view.model.edit(id, patch.0[id]);
                }
            }
        }
        return 0;
    }
    let pos = e::pos2(lp as i16 as f32, (lp >> 16) as i16 as f32);
    let mods = e::Modifiers {
        shift: GetKeyState(VK_SHIFT as i32) < 0,
        ctrl: GetKeyState(VK_CONTROL as i32) < 0,
        command: GetKeyState(VK_CONTROL as i32) < 0,
        ..Default::default()
    };
    let event = match msg {
        WM_MOUSEMOVE => Event::PointerMoved(pos),
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            if msg == WM_LBUTTONDOWN {
                SetFocus(hwnd);
                SetCapture(hwnd);
            } else {
                ReleaseCapture();
            }
            Event::PointerButton {
                pos,
                button: e::PointerButton::Primary,
                pressed: msg == WM_LBUTTONDOWN,
                modifiers: mods,
            }
        }
        WM_MOUSEWHEEL => Event::MouseWheel {
            unit: e::MouseWheelUnit::Point,
            delta: e::vec2(0., (wp >> 16) as i16 as f32 * 0.55),
            modifiers: mods,
        },
        WM_CHAR if (32..=65535).contains(&wp) => {
            Event::Text(char::from_u32(wp as u32).unwrap_or(' ').to_string())
        }
        WM_KEYDOWN | WM_KEYUP => {
            let key = match wp {
                8 => e::Key::Backspace,
                9 => e::Key::Tab,
                13 => e::Key::Enter,
                27 => e::Key::Escape,
                37 => e::Key::ArrowLeft,
                38 => e::Key::ArrowUp,
                36 => e::Key::Home,
                35 => e::Key::End,
                33 => e::Key::PageUp,
                34 => e::Key::PageDown,
                39 => e::Key::ArrowRight,
                40 => e::Key::ArrowDown,
                46 => e::Key::Delete,
                65 if mods.ctrl => e::Key::A,
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            };
            Event::Key {
                key,
                physical_key: None,
                pressed: msg == WM_KEYDOWN,
                repeat: false,
                modifiers: mods,
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    };
    if let Ok(mut canvas) = view.canvas.try_borrow_mut() {
        canvas.mods = mods;
        canvas.events.push(event)
    }
    view.dirty.set(if msg == WM_MOUSEWHEEL { 8 } else { 2 });
    InvalidateRect(hwnd, ptr::null(), 0);
    0
}
const WINDOW_CLASS: &str = "NoctaveOrchestraEditor";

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
        self.model.stop_audition();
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
            canvas: RefCell::new(Canvas::default()),
            last: Cell::new(None),
            dirty: Cell::new(3),
            poll: Cell::new(0),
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
        SetTimer(hwnd, 1, 33, None);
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

#[cfg(test)]
mod tests;
