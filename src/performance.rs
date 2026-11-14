//! Cheap, process-only performance samples for the DAW status bar.
//!
//! CPU is the process's accumulated kernel/user execution time divided by wall
//! time and all logical processors. RAM is the resident working set, including
//! instruments loaded into this process. This is separate from DSP deadline load.

use std::time::{Duration, Instant};

const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PerformanceSnapshot {
    /// Percentage of total logical-processor capacity used by this process.
    /// The first sample and failed measurements are unavailable, rather than 0%.
    pub cpu_percent: Option<f32>,
    /// Resident process working set in bytes, not total system RAM usage.
    pub ram_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default)]
struct RawProcessSample {
    cpu_time_100ns: Option<u64>,
    ram_bytes: Option<u64>,
}

/// Call from the UI thread; native reads happen at most once per second.
/// This monitor owns no thread or process handle and never sleeps.
pub struct ProcessMonitor {
    snapshot: PerformanceSnapshot,
    last_sample_at: Option<Instant>,
    last_cpu_time_100ns: Option<u64>,
    logical_processors: Option<usize>,
}

impl Default for ProcessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessMonitor {
    pub fn new() -> Self {
        Self {
            snapshot: PerformanceSnapshot::default(),
            last_sample_at: None,
            last_cpu_time_100ns: None,
            logical_processors: native::logical_processor_count(),
        }
    }

    pub fn poll(&mut self) -> PerformanceSnapshot {
        self.poll_at(Instant::now(), native::read_process_sample)
    }

    fn poll_at(
        &mut self,
        now: Instant,
        read: impl FnOnce() -> RawProcessSample,
    ) -> PerformanceSnapshot {
        let elapsed = self
            .last_sample_at
            .and_then(|last| now.checked_duration_since(last));
        if elapsed.is_some_and(|time| time < SAMPLE_INTERVAL) {
            return self.snapshot;
        }

        let sample = read();
        self.snapshot = PerformanceSnapshot {
            cpu_percent: self
                .last_cpu_time_100ns
                .zip(sample.cpu_time_100ns)
                .zip(elapsed)
                .zip(self.logical_processors)
                .and_then(|(((before, after), elapsed), processors)| {
                    cpu_percent(before, after, elapsed, processors)
                }),
            ram_bytes: sample.ram_bytes,
        };
        self.last_sample_at = Some(now);
        self.last_cpu_time_100ns = sample.cpu_time_100ns;
        self.snapshot
    }
}

fn cpu_percent(
    before_100ns: u64,
    after_100ns: u64,
    elapsed: Duration,
    logical_processors: usize,
) -> Option<f32> {
    if elapsed.is_zero() || logical_processors == 0 {
        return None;
    }
    let cpu_seconds = after_100ns.checked_sub(before_100ns)? as f64 / 10_000_000.0;
    let percentage = cpu_seconds / elapsed.as_secs_f64() / logical_processors as f64 * 100.0;
    percentage
        .is_finite()
        .then_some(percentage.clamp(0.0, 100.0) as f32)
}

#[cfg(windows)]
mod native {
    use super::RawProcessSample;
    use std::ffi::c_void;

    // ABI definitions follow Win32 FILETIME and PROCESS_MEMORY_COUNTERS:
    // https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low_date_time: u32,
        high_date_time: u32,
    }

    impl FileTime {
        fn ticks(&self) -> u64 {
            u64::from(self.low_date_time) | (u64::from(self.high_date_time) << 32)
        }
    }

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
        fn GetActiveProcessorCount(group_number: u16) -> u32;
    }

    pub(super) fn logical_processor_count() -> Option<usize> {
        // SAFETY: ALL_PROCESSOR_GROUPS requests a count only; it has no pointers.
        let count = unsafe { GetActiveProcessorCount(0xffff) };
        (count != 0).then_some(count as usize)
    }

    pub(super) fn read_process_sample() -> RawProcessSample {
        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        let size = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        let mut memory = ProcessMemoryCounters {
            cb: size,
            ..Default::default()
        };
        // SAFETY: the current-process pseudo-handle is valid for both queries
        // and must not be closed. All output pointers refer to live, writable,
        // correctly aligned repr(C) Win32 structures of the supplied size.
        let (times_ok, memory_ok) = unsafe {
            let process = GetCurrentProcess();
            (
                GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user),
                K32GetProcessMemoryInfo(process, &mut memory, size),
            )
        };
        RawProcessSample {
            cpu_time_100ns: (times_ok != 0)
                .then(|| kernel.ticks().checked_add(user.ticks()))
                .flatten(),
            ram_bytes: (memory_ok != 0).then_some(memory.working_set_size as u64),
        }
    }
}

#[cfg(not(windows))]
mod native {
    use super::RawProcessSample;

    pub(super) fn logical_processor_count() -> Option<usize> {
        None
    }

    pub(super) fn read_process_sample() -> RawProcessSample {
        RawProcessSample::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(processors: Option<usize>) -> ProcessMonitor {
        ProcessMonitor {
            snapshot: PerformanceSnapshot::default(),
            last_sample_at: None,
            last_cpu_time_100ns: None,
            logical_processors: processors,
        }
    }

    fn sample(cpu: Option<u64>, ram: Option<u64>) -> RawProcessSample {
        RawProcessSample {
            cpu_time_100ns: cpu,
            ram_bytes: ram,
        }
    }

    #[test]
    fn process_cpu_is_normalized_to_total_machine_capacity() {
        // One second of CPU over one second on four processors is 25%, not 100%.
        assert_eq!(
            cpu_percent(30, 10_000_030, Duration::from_secs(1), 4),
            Some(25.0)
        );
        assert_eq!(
            cpu_percent(0, 20_000_000, Duration::from_secs(2), 1),
            Some(100.0)
        );
        assert_eq!(cpu_percent(10, 10, Duration::from_secs(1), 4), Some(0.0));
        assert_eq!(
            cpu_percent(0, 100_000_000, Duration::from_secs(1), 4),
            Some(100.0)
        );
    }

    #[test]
    fn invalid_cpu_intervals_are_unavailable() {
        assert_eq!(cpu_percent(20, 10, Duration::from_secs(1), 4), None);
        assert_eq!(cpu_percent(10, 20, Duration::ZERO, 4), None);
        assert_eq!(cpu_percent(10, 20, Duration::from_secs(1), 0), None);
    }

    #[test]
    fn ui_frames_reuse_cached_sample_until_one_second() {
        let start = Instant::now();
        let mut monitor = monitor(Some(4));
        let first = monitor.poll_at(start, || sample(Some(100), Some(12_345)));
        assert_eq!(first.cpu_percent, None);
        assert_eq!(first.ram_bytes, Some(12_345));
        for milliseconds in [1, 16, 100, 999] {
            let snapshot = monitor.poll_at(start + Duration::from_millis(milliseconds), || {
                panic!("per-frame polling must not query the native process")
            });
            assert_eq!(snapshot, first);
        }
        let next = monitor.poll_at(start + Duration::from_secs(1), || {
            sample(Some(10_000_100), Some(24_680))
        });
        assert_eq!(next.cpu_percent, Some(25.0));
        assert_eq!(next.ram_bytes, Some(24_680));
    }

    #[test]
    fn missing_measurements_clear_stale_values_and_reset_cpu_baseline() {
        let start = Instant::now();
        let mut monitor = monitor(Some(4));
        monitor.poll_at(start, || sample(Some(100), Some(1_000)));
        let failed = monitor.poll_at(start + Duration::from_secs(1), || sample(None, None));
        assert_eq!(failed, PerformanceSnapshot::default());
        let recovered = monitor.poll_at(start + Duration::from_secs(2), || {
            sample(Some(30_000_100), Some(2_000))
        });
        assert_eq!(recovered.cpu_percent, None);
        assert_eq!(recovered.ram_bytes, Some(2_000));
        let next = monitor.poll_at(start + Duration::from_secs(3), || {
            sample(Some(40_000_100), None)
        });
        assert_eq!(next.cpu_percent, Some(25.0));
        assert_eq!(next.ram_bytes, None);
    }

    #[test]
    fn backward_clock_or_cpu_counter_does_not_report_zero_load() {
        let start = Instant::now();
        let mut monitor = monitor(Some(4));
        monitor.poll_at(start, || sample(Some(100), Some(1_000)));
        let backward_clock = monitor.poll_at(start - Duration::from_secs(1), || {
            sample(Some(200), Some(2_000))
        });
        assert_eq!(backward_clock.cpu_percent, None);
        let backward_counter = monitor.poll_at(start + Duration::from_secs(1), || {
            sample(Some(10), Some(3_000))
        });
        assert_eq!(backward_counter.cpu_percent, None);
    }

    #[test]
    fn unknown_processor_count_keeps_cpu_unavailable() {
        let start = Instant::now();
        let mut monitor = monitor(None);
        monitor.poll_at(start, || sample(Some(0), Some(1_000)));
        let snapshot = monitor.poll_at(start + Duration::from_secs(1), || {
            sample(Some(10_000_000), Some(2_000))
        });
        assert_eq!(snapshot.cpu_percent, None);
        assert_eq!(snapshot.ram_bytes, Some(2_000));
    }

    #[cfg(windows)]
    #[test]
    fn windows_reads_current_process_cpu_and_resident_memory() {
        let sample = native::read_process_sample();
        assert!(sample.cpu_time_100ns.is_some());
        assert!(sample.ram_bytes.is_some_and(|bytes| bytes > 0));
        assert!(native::logical_processor_count().is_some_and(|count| count > 0));
    }
}
