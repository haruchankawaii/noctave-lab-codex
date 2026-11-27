use std::{
    io,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};

use crate::bank::{Bank, FRAME_BYTES, PAGE_FRAMES, PREFIX_FRAMES, Sample, interpolate};

const PAGE_BYTES: usize = (PAGE_FRAMES + 1) * FRAME_BYTES;

struct Page {
    offset: usize,
    bytes: Box<[u8]>,
}

struct Slot {
    pending: AtomicUsize,
    page: RwLock<Page>,
}

#[derive(Clone, Copy)]
struct Request {
    slot: usize,
    offset: usize,
    length: usize,
}

struct Worker {
    requests: SyncSender<Request>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

pub struct Stream {
    bank: Arc<Bank>,
    slots: Arc<[Slot]>,
    worker: Option<Worker>,
}

impl Stream {
    pub fn new(bank: Arc<Bank>, taps: usize) -> Self {
        // Two fixed pages per active tap allow one to play while the next fills.
        let slots = (0..taps * 2)
            .map(|_| Slot {
                pending: AtomicUsize::new(0),
                page: RwLock::new(Page {
                    offset: 0,
                    bytes: vec![0; PAGE_BYTES].into_boxed_slice(),
                }),
            })
            .collect();
        Self {
            bank,
            slots,
            worker: None,
        }
    }

    pub fn start(&mut self) -> io::Result<()> {
        if self.worker.is_some() {
            return Ok(());
        }
        let (requests, queue) = mpsc::sync_channel::<Request>(self.slots.len());
        let stop = Arc::new(AtomicBool::new(false));
        let bank = Arc::clone(&self.bank);
        let slots = Arc::clone(&self.slots);
        let cancelled = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("Noctave Piano read-ahead".into())
            .spawn(move || {
                let mut read_buffer = vec![0; PAGE_BYTES];
                while let Ok(request) = queue.recv() {
                    if cancelled.load(Ordering::Relaxed) {
                        break;
                    }
                    let slot = &slots[request.slot];
                    if slot.pending.load(Ordering::Acquire) != request.offset {
                        continue;
                    }
                    let data = &mut read_buffer[..request.length];
                    if bank.read_page(request.offset, data).is_ok()
                        && let Ok(mut page) = slot.page.write()
                        && slot.pending.load(Ordering::Acquire) == request.offset
                    {
                        page.bytes[..request.length].copy_from_slice(data);
                        page.offset = request.offset;
                    }
                    let _ = slot.pending.compare_exchange(
                        request.offset,
                        0,
                        Ordering::AcqRel,
                        Ordering::Relaxed,
                    );
                }
            })?;
        self.worker = Some(Worker {
            requests,
            stop,
            thread,
        });
        Ok(())
    }

    #[inline]
    pub fn sample(
        &self,
        tap: usize,
        sample: Sample,
        phase: f64,
        offline: bool,
    ) -> Option<[f32; 2]> {
        let frame = phase as usize;
        let fraction = (phase - frame as f64) as f32;
        let current = frame / PAGE_FRAMES;
        if !offline
            && frame >= PREFIX_FRAMES - PAGE_FRAMES
            && (current + 1) * PAGE_FRAMES < sample.frames - 1
        {
            self.prefetch(Self::request(tap, sample, current + 1));
        }
        if frame < PREFIX_FRAMES {
            return Some(self.bank.prefix(sample, frame, fraction));
        }
        let request = Self::request(tap, sample, current);
        let slot = &self.slots[request.slot];
        let inner_frame = frame % PAGE_FRAMES;
        if let Ok(page) = slot.page.try_read()
            && page.offset == request.offset
        {
            return Some(interpolate(&page.bytes, inner_frame, fraction));
        }
        if !offline {
            self.prefetch(request);
            return None;
        }
        // An offline host may process more quickly than the disk worker.
        let mut page = slot.page.write().ok()?;
        if page.offset != request.offset {
            page.offset = 0;
            self.bank
                .read_page(request.offset, &mut page.bytes[..request.length])
                .ok()?;
            page.offset = request.offset;
        }
        Some(interpolate(&page.bytes, inner_frame, fraction))
    }

    fn request(tap: usize, sample: Sample, chunk: usize) -> Request {
        let first = chunk * PAGE_FRAMES;
        Request {
            slot: tap * 2 + chunk % 2,
            offset: sample.offset + first * FRAME_BYTES,
            length: (sample.frames - first).min(PAGE_FRAMES + 1) * FRAME_BYTES,
        }
    }

    fn prefetch(&self, request: Request) {
        let Some(worker) = &self.worker else { return };
        let slot = &self.slots[request.slot];
        if slot.pending.load(Ordering::Relaxed) == request.offset
            || slot
                .page
                .try_read()
                .is_ok_and(|page| page.offset == request.offset)
        {
            return;
        }
        slot.pending.store(request.offset, Ordering::Release);
        if worker.requests.try_send(request).is_err() {
            slot.pending.store(0, Ordering::Release);
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
            drop(worker.requests);
            let _ = worker.thread.join();
        }
    }
}
