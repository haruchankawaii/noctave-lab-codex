//! Configure Windows audio before capability probing. RAW here is a WASAPI
//! stream option, independent of the DAW's optional input gate.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowsStreamDiagnostics {
    pub raw: bool,
    pub low_latency: bool,
    pub period_frames: u32,
    pub buffer_frames: u32,
    pub default_period_frames: u32,
    pub minimum_period_frames: u32,
    pub fallback_reason: Option<String>,
}

/// On Windows, reset any cached capability client and select RAW before probing
/// formats. RAW is strict: the backend returns an error when Windows rejects it.
pub fn configure_device(
    device: &mut cpal::Device,
    raw: bool,
    low_latency: bool,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    if let cpal::platform::DeviceInner::Wasapi(device) = device.as_inner_mut() {
        device.set_stream_options(cpal::platform::WasapiStreamOptions { raw, low_latency });
    }
    // ASIO already exposes the driver's direct channels. WASAPI stream options
    // are irrelevant there and must not block the ASIO backend.
    #[cfg(not(target_os = "windows"))]
    let _ = (device, raw, low_latency);
    Ok(())
}

pub fn stream_diagnostics(stream: &cpal::Stream) -> Option<WindowsStreamDiagnostics> {
    #[cfg(target_os = "windows")]
    match stream.as_inner() {
        cpal::platform::StreamInner::Wasapi(stream) => {
            let info = stream.stream_info();
            Some(WindowsStreamDiagnostics {
                raw: info.raw,
                low_latency: info.low_latency,
                period_frames: info.period_frames,
                buffer_frames: info.buffer_frames,
                default_period_frames: info.default_period_frames,
                minimum_period_frames: info.minimum_period_frames,
                fallback_reason: info.fallback_reason.clone(),
            })
        }
        #[allow(unreachable_patterns)]
        _ => None,
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = stream;
        None
    }
}
