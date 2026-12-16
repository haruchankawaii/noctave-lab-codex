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

use crate::vst::{EditorState, NAME};
use egui::{self as e, Event, Pos2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_SHIFT,
};
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 636;
fn w(x: &str) -> Vec<u16> {
    x.encode_utf16().chain([0]).collect()
}
#[derive(Default)]
struct Canvas {
    ctx: e::Context,
    events: Vec<Event>,
    tex: std::collections::HashMap<e::TextureId, e::ColorImage>,
    pixels: Vec<u32>,
    mods: e::Modifiers,
}
impl Canvas {
    fn draw(
        &mut self,
        p: &mut crate::Patch,
        files: &mut crate::Assets,
        mon: Option<std::sync::Arc<crate::Monitor>>,
    ) {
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
                        crate::editor::draw(ui, p, files, mon.clone(), true);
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
        self.pixels.fill(0x17191e);
        for shape in self.ctx.tessellate(out.shapes, 1.) {
            let e::epaint::Primitive::Mesh(m) = shape.primitive else {
                continue;
            };
            let Some(tex) = self.tex.get(&m.texture_id) else {
                continue;
            };
            let clip = shape.clip_rect.intersect(rect);
            for tri in m.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| m.vertices[tri[i] as usize]);
                let ab = b.pos - a.pos;
                let ac = c.pos - a.pos;
                let det = ab.x * ac.y - ab.y * ac.x;
                if det.abs() < 1e-6 {
                    continue;
                }
                let min = a.pos.min(b.pos).min(c.pos).max(clip.min);
                let max = a.pos.max(b.pos).max(c.pos).min(clip.max);
                let solid = a.uv == Pos2::ZERO
                    && b.uv == Pos2::ZERO
                    && c.uv == Pos2::ZERO
                    && a.color == b.color
                    && b.color == c.color
                    && a.color.a() == 255;
                let fill =
                    (a.color.r() as u32) << 16 | (a.color.g() as u32) << 8 | a.color.b() as u32;
                for y in min.y as usize..max.y.ceil() as usize {
                    for x in min.x as usize..max.x.ceil() as usize {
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
        for id in out.textures_delta.free {
            self.tex.remove(&id);
        }
    }
}
struct Window {
    model: Rc<EditorState>,
    hwnd: Cell<HWND>,
    canvas: RefCell<Canvas>,
    last: Cell<Option<crate::Patch>>,
    dirty: Cell<u8>,
    poll: Cell<u32>,
    last_chunk: Cell<u64>,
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
    if msg == WM_NCDESTROY {
        KillTimer(hwnd, 1);
        view.model.stop_audition();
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
        if tick.is_multiple_of(3)
            && (tick.is_multiple_of(15)
                || view.model.monitor().is_some_and(|m| {
                    let position = m.chunks();
                    let active = position != view.last_chunk.get();
                    view.last_chunk.set(position);
                    active || m.audition.load(std::sync::atomic::Ordering::Relaxed) != 0
                }))
        {
            view.dirty.set(view.dirty.get().max(1));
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
        let mut files = view.model.files.borrow().clone();
        let before = patch;
        if let Ok(mut canvas) = view.canvas.try_borrow_mut() {
            if view.last.get() != Some(patch) || view.dirty.get() > 0 {
                canvas.draw(&mut patch, &mut files, view.model.monitor());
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
        if !view.model.commit_files(files) {
            view.dirty.set(1);
            return 0;
        }
        if patch != before {
            for i in 0..crate::N {
                if view.model.patch.get().0[i] != patch.0[i] {
                    view.model.edit(i, patch.0[i]);
                }
            }
        }
        view.model.service_audition();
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
#[test]
fn screenshot() {
    use crate::*;
    let mut c = Canvas::default();
    let mut p = factory()[400].patch;
    let mut files = Assets::default();
    let mon = std::sync::Arc::new(Monitor::default());
    macro_rules! draw {
        () => {
            c.draw(&mut p, &mut files, Some(mon.clone()))
        };
    }
    macro_rules! snap {
        ($name:expr) => {{
            if let Some(file) = std::env::var_os("FORGE_CAPTURE") {
                let mut engine = Engine::new(48000.);
                engine.monitor(mon.clone());
                engine.set_assets(&files).unwrap();
                engine.set_patch(p);
                engine.reset();
                engine.process(&mut dry_take(0, 48000)[..24000]);
                c.events.push(Event::PointerMoved(e::pos2(210., 614.)));
                draw!();
                draw!();
                let im = image::RgbImage::from_fn(WIDTH as u32, HEIGHT as u32, |x, y| {
                    let v = c.pixels[(y * WIDTH as u32 + x) as usize];
                    image::Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8])
                });
                im.save(std::path::Path::new(&file).with_file_name(format!("{}.png", $name)))
                    .unwrap();
            }
        }};
    }
    macro_rules! gesture {
        ($x:expr,$y:expr,$a:expr,$b:expr) => {{
            let start = e::pos2($x, $y);
            let end = e::pos2($a, $b);
            c.events.push(Event::PointerMoved(start));
            draw!();
            c.events.push(Event::PointerButton {
                pos: start,
                button: e::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            draw!();
            if start != end {
                c.events
                    .push(Event::PointerMoved(start + (end - start) * 0.22));
                draw!();
                c.events.push(Event::PointerMoved(end));
                draw!();
            }
            c.events.push(Event::PointerButton {
                pos: end,
                button: e::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
            draw!();
            draw!();
        }};
    }
    macro_rules! click {
        ($x:expr,$y:expr) => {
            gesture!($x, $y, $x, $y)
        };
    }
    for _ in 0..3 {
        draw!()
    }
    assert!(c.pixels.iter().any(|x| *x > 0x808080));
    snap!("quick");
    click!(337., 24.);
    snap!("forge-tab-0");
    let old = p;
    click!(327., 369.);
    assert_ne!(p.ix(SKIP), old.ix(SKIP), "stomp");
    gesture!(326., 180., 514., 180.);
    assert_eq!(p.ix(58), old.ix(57), "dragged pedal");
    assert_eq!(p.0[62], old.0[61], "dragged value");
    assert_ne!(p.ix(SKIP + 1), old.ix(SKIP), "dragged bypass");
    click!(813., 22.);
    click!(813., 22.);
    assert_eq!(p, old, "undo stomp and swap");
    click!(415., 24.);
    snap!("forge-tab-1");
    click!(492., 24.);
    snap!("forge-tab-2");
    gesture!(350., 265., 410., 305.);
    assert!(p.0[24] > 0.72 && p.0[26] > 0.8, "moved mic");
    click!(813., 22.);
    click!(570., 24.);
    snap!("forge-tab-3");
    click!(280., 175.);
    assert_eq!(p.ix(66), 0, "rack bypass");
    click!(280., 175.);
    assert_eq!(p.ix(66), old.ix(66), "rack restore");
    click!(646., 24.);
    snap!("forge-tab-4");
    click!(722., 24.);
    snap!("forge-tab-5");
    click!(438., 124.);
    assert_eq!(p.ix(MIDI), 1);
    click!(438., 124.);
    assert_eq!(p.ix(MIDI), 0);
    click!(908., 125.);
    snap!("midi-learn");
    click!(588., 216.);
    assert!(mon.receive_cc(&p, 0, 63));
    draw!();
    assert_eq!(files.midi.cc(0), 63);
    click!(899., 298.);
    assert!(files.midi.is_default());
    click!(438., 124.);
    click!(415., 24.);
    p.put(15, 0.);
    snap!("amp-clean");
    p.put(15, 8.);
    snap!("amp-british");
    p.put(15, 14.);
    snap!("amp-modern");
    p = old;
    click!(932., 124.);
    click!(374., 478.);
    assert_eq!(p.ix(NAM), 1, "enable capture");
    assert_eq!(files.capture, Capture::Clean);
    snap!("amp-neural");
    click!(425., 478.);
    assert_eq!(files.capture, Capture::Driven);
    click!(290., 125.);
    snap!("amp-b");
    let backup = p.0[85];
    gesture!(378., 339., 378., 357.);
    assert_ne!(p.0[85], backup, "switched from Neural A to amp B");
    click!(337., 24.);
    click!(385., 124.);
    snap!("rig-guitar");
    click!(490., 124.);
    p.put(10, -16.);
    click!(409., 246.);
    snap!("rig-input");
    click!(605., 246.);
    assert!(p.v(10) > -15., "DI input calibrated");
    click!(813., 22.);
    assert!((p.v(10) + 16.).abs() < 0.001);
    click!(570., 24.);
    click!(390., 124.);
    snap!("studio-enhance");
    click!(504., 124.);
    p.put(DOUBLE, 0.);
    snap!("studio-classic");
    draw!();
    click!(685., 235.);
    assert_eq!(p.ix(DOUBLE), 1);
    p.put(DOUBLE, 3.);
    p.put(56, 68.);
    snap!("studio-double");
    click!(586., 81.);
    snap!("my-rigs");
    click!(586., 81.);
    let original = (p, files.clone());
    click!(659., 78.);
    p.put(2, 23.);
    click!(661., 79.);
    assert_eq!((p, files.clone()), original);
    click!(661., 79.);
    assert!((p.v(2) - 23.).abs() < 0.01);
    click!(147., 594.);
    assert_eq!(mon.audition.load(std::sync::atomic::Ordering::Relaxed), 257);
    click!(147., 594.);
    assert_eq!(mon.audition.load(std::sync::atomic::Ordering::Relaxed), 0);
}

const WINDOW_CLASS: &str = "NoctaveForgeEditor";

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
            canvas: RefCell::new(Canvas::default()),
            last: Cell::new(None),
            dirty: Cell::new(3),
            poll: Cell::new(0),
            last_chunk: Cell::new(0),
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
