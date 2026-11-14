//! ASIO driver information and its native settings panel.
//! Device handles remain alive during all SDK calls. No endpoint settings or
//! driver selection are changed by the queries in this module.
use cpal::Device;

pub fn driver_names() -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        let host = cpal::host_from_id(cpal::HostId::Asio).map_err(|error| error.to_string())?;
        match host.as_inner() {
            cpal::platform::HostInner::Asio(host) => Ok(host.driver_names()),
            _ => Err("ASIO host unavailable".into()),
        }
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

pub fn channel_names(device: &Device) -> Result<(Vec<String>, Vec<String>), String> {
    #[cfg(windows)]
    if let cpal::platform::DeviceInner::Asio(device) = device.as_inner() {
        return Ok((
            device
                .channel_names(true)
                .map_err(|error| error.to_string())?,
            device
                .channel_names(false)
                .map_err(|error| error.to_string())?,
        ));
    }
    let _ = device;
    Err("The selected device uses a different audio backend".into())
}

pub fn buffer_parameters(device: &Device) -> Option<(u32, u32, u32, i32)> {
    #[cfg(windows)]
    if let cpal::platform::DeviceInner::Asio(device) = device.as_inner() {
        return device.buffer_parameters().ok();
    }
    let _ = device;
    None
}

// These two public SDK functions are already linked by CPAL's asio-sys. Their
// MSVC names are declared here because asio-sys does not expose them to Rust.
// The ASIO SDK stays an external build dependency; its source is not vendored.
#[cfg(all(windows, target_arch = "x86_64", target_env = "msvc"))]
unsafe extern "C" {
    #[link_name = "\u{1}?ASIOControlPanel@@YAJXZ"]
    fn asio_control_panel() -> i32;
    #[link_name = "\u{1}?ASIOGetLatencies@@YAJPEAJ0@Z"]
    fn asio_get_latencies(input: *mut i32, output: *mut i32) -> i32;
}

pub fn open_control_panel(device: &Device) -> Result<(), String> {
    #[cfg(all(windows, target_arch = "x86_64", target_env = "msvc"))]
    if let cpal::platform::DeviceInner::Asio(device) = device.as_inner() {
        // The application drops its Engine/streams before entering this method.
        // The retained device keeps the SDK loaded, so release its old audio
        // buffers explicitly to let the panel change hardware and channel counts.
        device.driver.stop().map_err(|error| error.to_string())?;
        device
            .driver
            .dispose_buffers()
            .map_err(|error| error.to_string())?;
        // The caller keeps the ASIO Device/Driver alive for the duration.
        let result = unsafe { asio_control_panel() };
        if result == 0 || result == 0x3f4847a0 {
            return Ok(());
        }
        return Err(format!(
            "The ASIO driver could not open its panel ({result})"
        ));
    }
    let _ = device;
    Err("ASIO control panel is unavailable for this device".into())
}

pub fn latencies(device: &Device) -> Option<(i32, i32)> {
    #[cfg(all(windows, target_arch = "x86_64", target_env = "msvc"))]
    if matches!(device.as_inner(), cpal::platform::DeviceInner::Asio(_)) {
        let (mut input, mut output) = (0, 0);
        let result = unsafe { asio_get_latencies(&mut input, &mut output) };
        if (result == 0 || result == 0x3f4847a0) && input >= 0 && output >= 0 {
            return Some((input, output));
        }
    }
    let _ = device;
    None
}

/// Poll native driver changes without invoking any SDK call from a callback.
/// A true result remains pending until the host recreates its audio streams.
pub fn needs_restart(device: &Device) -> bool {
    #[cfg(windows)]
    if let cpal::platform::DeviceInner::Asio(device) = device.as_inner() {
        return device.restart_required();
    }
    let _ = device;
    false
}

pub const CHANGE_DRIVER: u32 = 1;
pub const CHANGE_BUFFER: u32 = 2;
pub const CHANGE_LATENCY: u32 = 4;
pub const LATENCY_CHANGED: u32 = CHANGE_LATENCY;
pub const CHANGE_SAMPLE_RATE: u32 = 8;
pub const CHANGE_CLOCK_SOURCE: u32 = 16;

/// Native changes pending for the control thread; latency alone is metadata.
pub fn pending_changes(device: &Device) -> u32 {
    #[cfg(windows)]
    if let cpal::platform::DeviceInner::Asio(device) = device.as_inner() {
        return device.pending_change_reasons();
    }
    let _ = device;
    0
}

/// Call before refreshing SDK latency metadata so later notices remain pending.
pub fn acknowledge_latency_change(device: &Device) {
    #[cfg(windows)]
    if let cpal::platform::DeviceInner::Asio(device) = device.as_inner() {
        device.acknowledge_latency_change();
    }
    let _ = device;
}
