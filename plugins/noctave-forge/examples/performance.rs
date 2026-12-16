//! Offline same-thread callback benchmark. Numbers include the monitors,
//! both sides of the stereo processor and the selected guitar rig.
use noctave_forge::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};
struct Counter;
static ALLOC: AtomicUsize = AtomicUsize::new(0);
static FREE: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        FREE.fetch_add(1, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counter = Counter;
fn bench(
    name: &str,
    source: usize,
    prog: usize,
    quality: usize,
    capture: Capture,
    rate: u32,
    block: usize,
    tune: usize,
) {
    let mut dry = dry_take(source, rate);
    let files = Assets {
        capture,
        ..Assets::default()
    };
    let mut p = factory()[prog].patch;
    p.put(13, quality as f32);
    p.put(DROP, tune as f32);
    if !matches!(files.capture, Capture::None) {
        p.put(NAM, 1.);
    }
    let mut engine = Engine::new(rate as f32);
    engine.set_assets(&files).unwrap();
    engine.set_patch(p);
    engine.reset();
    engine.monitor(monitor(0));
    let mut stats = Vec::with_capacity(dry.len() / block + 1);
    let period = 1e6 * block as f64 / rate as f64;
    let mut peak = 0f32;
    let (a0, f0) = (ALLOC.load(Relaxed), FREE.load(Relaxed));
    for frames in dry.chunks_exact_mut(block).take(2 * rate as usize / block) {
        let t = Instant::now();
        engine.process(frames);
        stats.push(t.elapsed().as_secs_f64() * 1e6);
        for v in frames.iter().flatten() {
            assert!(v.is_finite());
            peak = peak.max(v.abs());
        }
    }
    let (n, d) = (ALLOC.load(Relaxed) - a0, FREE.load(Relaxed) - f0);
    stats.sort_by(f64::total_cmp);
    let count = stats.len();
    let med = stats[count / 2];
    let p95 = stats[count * 95 / 100];
    let p99 = stats[count * 99 / 100];
    println!(
        "{name},{rate},{block},{period:.1},{med:.1},{p95:.1},{p99:.1},{:.2},{},{n},{d},{:.2}",
        100. * med / period,
        engine.latency_frames(),
        20. * peak.log10()
    );
    assert_eq!((n, d), (0, 0), "allocation or free inside processing");
    assert!(peak > 0.001 && peak <= 1.);
}
fn main() {
    println!(
        "Rig,Hz,Frames,Budget_us,Median_us,P95_us,P99_us,Median_budget_percent,Latency_frames,Allocs,Frees,Peak_dBFS"
    );
    for n in [64, 128, 256] {
        for (name, take, prog, quality, capture, tune) in [
            ("Clean", 0, 0, 1, Capture::None, 0),
            ("Djent live", 3, 340, 0, Capture::None, 0),
            ("Djent -5", 3, 340, 1, Capture::None, 5),
            ("Shoegaze", 4, 400, 1, Capture::None, 0),
            ("Thall ultra", 3, 360, 2, Capture::None, 0),
            ("NAM live", 0, 0, 0, Capture::Clean, 0),
            ("NAM studio", 3, 340, 1, Capture::Driven, 0),
            ("NAM studio -7", 4, 400, 1, Capture::Driven, 7),
        ] {
            bench(name, take, prog, quality, capture, 48000, n, tune)
        }
    }
    for r in [44100, 96000] {
        bench("NAM rate conversion", 1, 0, 1, Capture::Clean, r, 128, 0)
    }
}
