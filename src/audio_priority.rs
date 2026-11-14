//! Register only the render worker with the Windows multimedia scheduler.
//! Native UI stays at ordinary priority. Registration failure is nonfatal.
#[cfg(target_os = "windows")]
pub(super) struct RenderPriority(*mut std::ffi::c_void);

#[cfg(target_os = "windows")]
#[link(name = "avrt")]
unsafe extern "system" {
    fn AvSetMmThreadCharacteristicsW(task: *const u16, index: *mut u32) -> *mut std::ffi::c_void;
    fn AvSetMmThreadPriority(handle: *mut std::ffi::c_void, priority: i32) -> i32;
    fn AvRevertMmThreadCharacteristics(handle: *mut std::ffi::c_void) -> i32;
}

#[cfg(target_os = "windows")]
impl RenderPriority {
    pub(super) fn register() -> Self {
        let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
        let mut index = 0;
        // SAFETY: task is NUL-terminated UTF-16, index is writable, and this
        // handle is created and later reverted on this same render thread.
        let handle = unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index) };
        if !handle.is_null() {
            // AVRT_PRIORITY_HIGH = 1. MMCSS manages resource quotas and returns
            // ordinary scheduling automatically when this guard is dropped.
            unsafe {
                AvSetMmThreadPriority(handle, 1);
            }
        }
        Self(handle)
    }
}

#[cfg(target_os = "windows")]
impl Drop for RenderPriority {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: an unreverted handle owned by this thread, created above.
            unsafe {
                AvRevertMmThreadCharacteristics(self.0);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) struct RenderPriority;

#[cfg(not(target_os = "windows"))]
impl RenderPriority {
    pub(super) fn register() -> Self {
        Self
    }
}
