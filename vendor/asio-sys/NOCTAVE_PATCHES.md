# RustAudio asio-sys 0.2.6

Upstream: https://github.com/RustAudio/cpal/tree/master/asio-sys

The package retains its upstream Apache-2.0 license. The Steinberg ASIO SDK is
an external build dependency and is not included in this directory.

Local corrections:

- Initialize every `ASIODriverInfo` field before `ASIOInit`, including ASIO host
  version 2 and a null `sysRef`. The SDK reads `sysRef` before returning its
  result; the upstream uninitialized structure could pass a random HWND into
  a native driver and crash while changing audio backends.
- Release the loaded SDK driver when native initialization fails, since that
  failure does not create a Rust driver whose destructor can perform cleanup.
- Cover both initialization inputs and failure cleanup with tests that do not
  open hardware or an installed driver.
- Publish reset/clock-source/sample-rate/buffer/latency changes through an
  atomic restart signal. SDK callbacks never stop or recreate the driver.
  A full reset remains pending across an input-only to duplex buffer rebuild;
  setup changes are acknowledged only before preparing new buffers. The host
  polls the signal on its control thread and finalizes capture asynchronously.
- Latency notifications are metadata and can be acknowledged independently;
  they no longer request a driver restart. The expected rate is published
  before SetSampleRate and restored on failure; an unchanged-rate callback
  or time-info flag does not stop a working stream. Structural resets,
  buffer changes, changed rates and clock-source changes still require reinit.
