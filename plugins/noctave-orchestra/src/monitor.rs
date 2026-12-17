//! Main-thread pairing only. The audio thread reads a single preview command
//! per block and publishes key activity atomically without touching the editor.
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

#[derive(Default)]
pub struct Monitor {
    pub key: u64,
    request: AtomicU32,
    keys: [AtomicU64; 2],
}

fn links() -> &'static Mutex<HashMap<u64, Weak<Monitor>>> {
    static LINKS: OnceLock<Mutex<HashMap<u64, Weak<Monitor>>>> = OnceLock::new();
    LINKS.get_or_init(Default::default)
}
impl Monitor {
    pub fn register() -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let monitor = Arc::new(Self {
            key: NEXT.fetch_add(1, Ordering::Relaxed),
            request: Default::default(),
            keys: Default::default(),
        });
        links()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(monitor.key, Arc::downgrade(&monitor));
        monitor
    }
    pub fn lookup(id: u64) -> Option<Weak<Self>> {
        links().lock().ok()?.get(&id).cloned()
    }
    pub fn preview(&self, note: u8, velocity: u8) {
        let packed = u32::from(note.min(127)) + 1 + (u32::from(velocity.clamp(1, 127)) << 8);
        self.request.store(packed, Ordering::Release);
    }
    pub fn stop(&self) {
        self.request.store(0, Ordering::Release);
    }
    pub fn command(&self) -> Option<(i16, f32)> {
        let v = self.request.load(Ordering::Acquire);
        (v != 0).then_some(((v & 255) as i16 - 1, (v >> 8) as f32 / 127.))
    }
    pub fn active(&self) -> [u64; 2] {
        self.keys
            .each_ref()
            .map(|word| word.load(Ordering::Relaxed))
    }
    pub fn clear(&self) {
        self.stop();
        for x in &self.keys {
            x.store(0, Ordering::Relaxed);
        }
    }
    pub fn set(&self, note: i16, active: bool) {
        let key = note as usize;
        let Some(bits) = self.keys.get(key / 64) else {
            return;
        };
        let mask = 1_u64 << (key % 64);
        if active {
            bits.fetch_or(mask, Ordering::Relaxed);
        } else {
            bits.fetch_and(!mask, Ordering::Relaxed);
        }
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        if let Ok(mut m) = links().lock() {
            m.remove(&self.key);
        }
    }
}
