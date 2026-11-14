# Noctave Lab Windows audio changes

This is CPAL 0.16.0 (Apache-2.0), vendored from the crates.io release. Changes
are limited to the Windows WASAPI/ASIO backends and their public platform exports.

## WASAPI

- `WasapiDevice::set_stream_options` opts into strict WASAPI RAW capture before
  capability queries. RAW uses `IAudioClient2::SetClientProperties`; capture is
  categorized as `Other`, rendering as `Media`. RAW rejection is returned to the
  caller. It is never silently retried as a processed stream.
- Opt-in low latency uses `IAudioClient3::GetSharedModeEnginePeriod` and
  `InitializeSharedAudioStream`. Requested periods are aligned to the engine's
  legal range. A locked engine period is matched when the format agrees.
- Drivers without usable IAudioClient3 use the legacy default shared period.
  `WasapiStream::stream_info` reports the actual negotiated period, RAW status,
  and any latency fallback reason. A requested buffer duration is never reported
  as the actual callback period.
- Callback threads register with MMCSS `Pro Audio`, retain the registration for
  the thread lifetime, and revert on exit. The fallback uses `GetCurrentThread`
  rather than incorrectly treating a thread ID as a handle.
- Capture handles WASAPI `SILENT` packets without dereferencing a possibly null
  buffer, and estimates timestamps only for packets explicitly flagged with a
  timestamp error. This prevents invalid packets from corrupting recording time.
- Output timestamps estimate the first callback frame's playback time from
  `GetCurrentPadding` (queued frames), rather than the empty writable buffer
  space. Driver/device delay beyond that queue remains outside this estimate.

RAW bypasses Windows signal processing except for always-on endpoint APO,
driver, and hardware processing. It cannot repair a device that exposes a
hardware or firmware mono mix as two identical channels.

## ASIO

- `AsioHost::device_from_name` initializes only the requested driver. Selecting
  ASIO4ALL must not load or initialize unrelated drivers that precede it in the
  registry. A failed selected driver returns its error without trying another.
- `AsioDevice::channel_names` exposes the names returned by `ASIOGetChannelInfo`
  for the actual input/output driver channels; the UI can map channel slots
  without assuming they correspond to physical microphone/guitar ports.
- `AsioDevice::restart_required` publishes SDK reset, clock, sample-rate, buffer
  and latency changes for the application control thread. Callback code only
  marks an atomic signal; the UI finalizes capture and stops the engine through
  a bounded asynchronous barrier before asking the user to Apply again.
- `AsioDevice::buffer_parameters` exposes minimum/maximum/preferred/granularity
  information. Device enumeration does not initialize every installed driver
  merely to display its name.
- Integer PCM stored in a 32-bit container with 16/18/20/24 valid bits is
  supported in both endiannesses. Input is normalized into full-range CPAL I32;
  output is converted back to the ASIO container alignment. Regression tests
  cover quiet signal, sign, scale and round trips rather than treating these
  driver formats as unsupported or attenuating them by the padding bits.

The application uses the existing SDK calls for the ASIO driver control panel
and reported input/output latencies. SDK source remains an external build
dependency. ASIO4ALL channel names and buffers follow its selected hardware
profile; the presence of ASIO4ALL does not guarantee that DS-ORCA is selected.

References:

- https://learn.microsoft.com/en-us/windows/win32/api/audioclient/ne-audioclient-audclnt_streamoptions
- https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/low-latency-audio
- https://learn.microsoft.com/en-us/windows/win32/api/audiosessiontypes/ne-audiosessiontypes-audio_stream_category
