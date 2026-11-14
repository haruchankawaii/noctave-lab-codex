# Native PDF design revision

These screenshots show the Rust/egui application, captured at 1600 x 1000 with
an offline QA project. They document the header, mixing console and generic
instrument editor from the supplied visual references.

The instrument view uses a saved BBC parameter snapshot. Audio devices and
plugin DSP are not activated by this visual fixture. Meter values represent
available telemetry; no playback meters have been invented for tracks/buses.

The native application retains its existing recording, routing, effects,
Undo and project actions. Smaller windows wrap header groups and allow the
instrument editor to scroll. See [Sky UI](../../SKY_UI.md) for current controls
and verification boundaries.
