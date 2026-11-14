# Native UI graphics

Windows builds from 0.21.1 use Wgpu with DirectX 12. The application's previous
OpenGL renderer encountered a native access violation in Intel's OpenGL ICD
after an audio import. Switching the UI backend avoids initializing that ICD;
it does not change the installed driver or audio device configuration.

The UI prefers a low-power adapter, uses VSync with two queued frames and no
MSAA, depth or stencil buffer. This affects UI drawing; MIDI, audio processing,
shared drum instances and frozen source caches keep their existing paths.
The device requests `MemoryHints::MemoryUsage`, retaining egui's original
feature/limit contract while using smaller allocation pools for the 2D UI.

Native validation on the installed Intel UHD adapter rendered a real 24-bit,
44.1 kHz stereo humming import in Ideas through DX12 and closed normally.
The imported clip and source editor were visible. This offline hidden-window
test did not open an audio device or third-party plugin editor; it is not a
physical audio underrun measurement.

`NOCTAVE_UI_RENDERER=glow` explicitly selects the older OpenGL renderer for
compatibility diagnostics. Windows never silently falls back to it. Non-Windows
builds retain Glow. `auto`, `wgpu`, `dx12` and `directx12` select DirectX 12 on
Windows; an invalid override returns a startup error.

Keep Cargo.lock committed: the GPU allocator and Wgpu HAL must use the same
Windows 0.58 bindings, while CPAL uses Windows 0.54. Updating the lockfile must
preserve that dependency alignment. Build and CI with `--locked`.
