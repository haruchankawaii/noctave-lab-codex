//! Native UI backend selection. Windows uses DirectX 12 rather than the OpenGL ICD.
//!
//! `NOCTAVE_UI_RENDERER=glow` is an explicit compatibility override; startup must not
//! silently fall back to the driver that terminated a previous session.

use eframe::NativeOptions;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    DirectX12,
    Glow,
}

impl Backend {
    fn from_override(value: Option<&str>, windows: bool) -> Result<Self, String> {
        match value.map(str::trim) {
            None | Some("" | "auto") => Ok(if windows { Self::DirectX12 } else { Self::Glow }),
            Some("glow") => Ok(Self::Glow),
            Some("dx12" | "directx12" | "wgpu") if windows => Ok(Self::DirectX12),
            Some("dx12" | "directx12" | "wgpu") => {
                Err("The DirectX 12 renderer is available only on Windows".into())
            }
            Some(value) => Err(format!(
                "Unknown NOCTAVE_UI_RENDERER value {value:?}; use auto, dx12 or glow"
            )),
        }
    }
}

/// Configure the native renderer without changing global environment or drivers.
///
/// The caller supplies the optional `NOCTAVE_UI_RENDERER` value so tests and diagnostics
/// do not need to mutate process-wide environment variables.
pub fn configure(
    options: &mut NativeOptions,
    renderer_override: Option<&str>,
) -> Result<(), String> {
    match Backend::from_override(renderer_override, cfg!(windows))? {
        Backend::Glow => options.renderer = eframe::Renderer::Glow,
        Backend::DirectX12 => {
            options.renderer = eframe::Renderer::Wgpu;
            options.multisampling = 0;
            options.depth_buffer = 0;
            options.stencil_buffer = 0;
            options.wgpu_options.present_mode = eframe::wgpu::PresentMode::AutoVsync;
            options.wgpu_options.desired_maximum_frame_latency = Some(2);
            let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
            // Do not inherit WGPU_BACKEND=gl or initialize any OpenGL instance.
            setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
            setup.power_preference = eframe::wgpu::PowerPreference::LowPower;
            let device_descriptor = setup.device_descriptor.clone();
            setup.device_descriptor =
                Arc::new(move |adapter| memory_efficient_descriptor(device_descriptor(adapter)));
            options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
        }
    }
    Ok(())
}

fn memory_efficient_descriptor(
    mut descriptor: eframe::wgpu::DeviceDescriptor<'static>,
) -> eframe::wgpu::DeviceDescriptor<'static> {
    // DX12 uses smaller allocation pools for a 2D UI. Keep egui's requested
    // limits/features intact; this hint does not cap texture or buffer sizes.
    descriptor.memory_hints = eframe::wgpu::MemoryHints::MemoryUsage;
    descriptor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_defaults_do_not_select_the_opengl_driver() {
        for value in [None, Some(""), Some("auto"), Some(" dx12 "), Some("wgpu")] {
            assert_eq!(Backend::from_override(value, true), Ok(Backend::DirectX12));
        }
        assert_eq!(Backend::from_override(None, false), Ok(Backend::Glow));
    }

    #[test]
    fn opengl_requires_an_explicit_override_on_windows() {
        assert_eq!(
            Backend::from_override(Some("glow"), true),
            Ok(Backend::Glow)
        );
        assert!(Backend::from_override(Some("gl"), true).is_err());
        assert!(Backend::from_override(Some("dx12"), false).is_err());
    }

    #[test]
    fn invalid_override_does_not_modify_native_options() {
        let mut options = NativeOptions {
            renderer: eframe::Renderer::Glow,
            multisampling: 4,
            ..Default::default()
        };
        assert!(configure(&mut options, Some("unknown")).is_err());
        assert_eq!(options.renderer, eframe::Renderer::Glow);
        assert_eq!(options.multisampling, 4);
    }

    #[test]
    fn memory_hint_preserves_device_contract() {
        let descriptor = eframe::wgpu::DeviceDescriptor {
            label: Some("egui device contract"),
            required_features: eframe::wgpu::Features::DEPTH32FLOAT_STENCIL8,
            required_limits: eframe::wgpu::Limits {
                max_texture_dimension_2d: 8192,
                max_bind_groups: 6,
                ..Default::default()
            },
            ..Default::default()
        };
        let expected = descriptor.clone();
        let changed = memory_efficient_descriptor(descriptor);
        assert!(matches!(
            changed.memory_hints,
            eframe::wgpu::MemoryHints::MemoryUsage
        ));
        assert_eq!(changed.label, expected.label);
        assert_eq!(changed.required_features, expected.required_features);
        assert_eq!(changed.required_limits, expected.required_limits);
        assert_eq!(
            changed.experimental_features.is_enabled(),
            expected.experimental_features.is_enabled()
        );
        assert!(matches!(changed.trace, eframe::wgpu::Trace::Off));
    }

    #[cfg(windows)]
    #[test]
    fn windows_configuration_excludes_gl_and_bounds_ui_work() {
        let mut options = NativeOptions::default();
        configure(&mut options, None).unwrap();
        assert_eq!(options.renderer, eframe::Renderer::Wgpu);
        assert_eq!(options.multisampling, 0);
        assert_eq!(options.depth_buffer, 0);
        assert_eq!(options.stencil_buffer, 0);
        assert_eq!(
            options.wgpu_options.present_mode,
            eframe::wgpu::PresentMode::AutoVsync
        );
        assert_eq!(options.wgpu_options.desired_maximum_frame_latency, Some(2));
        let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = options.wgpu_options.wgpu_setup else {
            panic!("A fresh DirectX 12 instance must be configured");
        };
        assert_eq!(
            setup.instance_descriptor.backends,
            eframe::wgpu::Backends::DX12
        );
        assert_eq!(
            setup.power_preference,
            eframe::wgpu::PowerPreference::LowPower
        );
    }
}
