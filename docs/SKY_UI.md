# Sky Blue UI Design & Implementation Guide (`noctave-lab-gemini`)

> **Scope:** This document specifies the Sky Blue UI implemented in `noctave-lab-gemini` across `src/theme.rs`, `src/widgets.rs`, `src/phosphor.rs`, `src/phosphor_codepoints.rs`, and `src/views/*`.

## 1. Visual Language & Design Tokens (`src/theme.rs`)

`noctave-lab-gemini` uses a high-clarity light desktop DAW aesthetic ("Sky Blue UI") built on crisp white cards floating over a cool neutral canvas, accented by azure/sky-blue active controls, semantic badges, and minimal hairline borders.

### Color Palette

| Token | RGB / Hex | Usage |
|---|---|---|
| `BG_CANVAS` | `rgb(245, 247, 250)` (`#F5F7FA`) | Application & workspace canvas background |
| `SURFACE_WHITE` | `rgb(255, 255, 255)` (`#FFFFFF`) | Primary cards, top bar, sidebars, strips, modals |
| `SURFACE_SUBTLE` | `rgb(248, 250, 252)` (`#F8FAFC`) | Hover controls, headers, subtle panels |
| `SURFACE_MUTED` | `rgb(241, 245, 249)` (`#F1F5F9`) | Faint fills, dividers, recessed tracks |
| `BORDER_SUBTLE` | `rgb(226, 232, 240)` (`#E2E8F0`) | Hairline card/control strokes |
| `BORDER_STRONG` | `rgb(203, 213, 225)` (`#CBD5E1`) | Panel splitters, focused/hovered borders |
| `TEXT_PRIMARY` | `rgb(15, 23, 42)` (`#0F172A`) | Headlines, labels, active values |
| `TEXT_SECONDARY` | `rgb(71, 85, 105)` (`#475569`) | Secondary metadata and body labels |
| `TEXT_MUTED` | `rgb(100, 116, 139)` (`#64748B`) | Lane titles, helper captions |
| `TEXT_FAINT` | `rgb(148, 163, 184)` (`#94A3B8`) | Disabled hints, base grid annotations |
| `ACCENT_BLUE` | `rgb(22, 132, 230)` (`#1684E6`) | Primary buttons, active pills, knobs, EQ curve, playhead indicator |
| `ACCENT_BLUE_HOVER` | `rgb(18, 118, 209)` (`#1276D1`) | Primary button hover state |
| `ACCENT_BLUE_SOFT` | `rgb(235, 244, 255)` (`#EBF4FF`) | Selected pill / active item fill |
| `ACCENT_BLUE_TINT` | `rgb(219, 234, 254)` (`#DBEAFE`) | Selection rectangles & MIDI clip tint |
| `ACCENT_BLUE_BORDER` | `rgb(147, 197, 253)` (`#93C5FD`) | Active control border |
| `ACCENT_CYAN` | `rgb(14, 165, 233)` (`#0EA5E9`) | Audio track badge & effect glyph accents |
| `ACCENT_PURPLE` | `rgb(124, 58, 237)` (`#7C3AED`) | MIDI/Harmony blocks and `Map` badge |
| `ACCENT_AMBER` | `rgb(217, 119, 6)` (`#D97706`) | Section markers, Idea/Step states, warnings |
| `ACCENT_GREEN` | `rgb(22, 163, 74)` (`#16A34A`) | Active monitor/routing and positive indicators |
| `PLAYHEAD_RED` | `rgb(239, 68, 68)` (`#EF4444`) | Unbroken timeline playhead, record arm, errors |

#### Export Accent & Header Pill Tokens (`src/views/top_bar.rs`)

Instead of a heavy dark LCD block or nested sky-blue box, the center readouts (`bar.beat.sixteenth`, `BPM`, `Time Signature`, `Key Signature`) match the uniform neutral `SURFACE_WHITE` / `SURFACE_MUTED` + `1px BORDER_SUBTLE` header pill language (`30.0px` height, `8px` radius), while the primary Export CTA uses sky-blue tokens:

- `SKY_SOLID`: `rgb(14, 165, 233)` (`#0EA5E9`), Hover `SKY_SOLID_HOVER`: `rgb(2, 132, 199)` (`#0284C7`)

### Typography, Icons, Geometry & Elevation

- **Proportional Fonts (`src/theme.rs`):** `Segoe UI` (`segoeui.ttf` / `seguisb.ttf` / `segoeuib.ttf`) on Windows, falling back to bundled `assets/fonts/Manrope-Regular.ttf`. Exposed via `font_regular(size)`, `font_semibold(size)`, and `font_bold(size)`.
- **Monospace Fonts (`src/theme.rs`):** `Consolas` (`consola.ttf`) with fallback to bundled `assets/fonts/JetBrainsMono-Regular.ttf`. Used for transport time/BPM/CPU/RAM counters and knob/meter readouts (`font_mono(size)`).
- **Icons (`src/phosphor.rs`, `src/phosphor_codepoints.rs`):** Bundled `assets/fonts/Phosphor.ttf` embedded into the `Proportional` and `"phosphor"` font families so glyphs render inline across buttons, track controls, and library categories (with distinct per-effect icons in the browser and rack).
- **Radius & Elevation:**
  - `main_card_frame()`: `12px` corner radius, `1px BORDER_SUBTLE` stroke, shadow `offset: [0, 2]`, `blur: 10`, `rgba(15, 23, 42, 12/255)`.
  - `inner_card_frame()`: `10px` corner radius, `1px BORDER_SUBTLE` stroke, `Margin::same(12)`.
  - Interactive widgets / pills / dropdowns: `8px` corner radius, `8x8px` item spacing, `10x5px` button padding.
- **Language Policy:** 100% English labels, tooltips, menus, and status notifications across all `src/views/*` modules.

---

## 2. Application Shell & 5-Zone Dockable Layout (`src/views/mod.rs`)

The root shell (`views::show`) renders five coordinated zones cleanly without overlap:

1. **Top Header & Transport (`src/views/top_bar.rs`):** Fixed `56.0px` height (`34.0px` centered content band with balanced top/bottom margin).
   - **Left:** Custom brand glyph (`widgets::draw_brand_logo`), session menu (`New Project`, `Open Project`, `Save`, `Save As`, `Import Audio/MIDI`, `Export MIDI`, `Rescan VST3 Plugins`), and `Arrange | Ideas | Mixing` workspace segmented control.
   - **Center:** Uniform `32.0px` circular vector Play/Pause, Stop, and Record buttons; aligned `30.0px` `SURFACE_WHITE`/`BORDER_SUBTLE` readout pills for Playhead (`bar.beat.sixteenth`), inline-editable BPM, editable Time Signature popup (e.g. `4/4`, `3/4`, `6/8` synced to Arrangement and Piano Roll grids), and Key/Scale selector; matching `30.0px` Loop/Metronome/Follow toggles, live `COUNT-IN` / `LL REC` recording badges, and an explicit `Panic` (All Notes Off) button.
   - **Right:** CPU/RAM telemetry badge, Chromatic Tuner trigger, Undo/Redo, independent panel toggles (`Library`, `Bottom Dock`, `Inspector`), Help (`?`), Audio Settings, and `Export` button (supporting WAV, 24-bit lossless `Export Master Mix (FLAC 24-bit)...`, stems, and `Bundle Audio Format` selector).
2. **Left Library Browser (`src/views/library.rs`):** Default `224.0px` width, user-resizable via the right border handle across `150.0..=420.0px`.
   - Compact `search...` box with low-opacity subtle surface styling.
   - Filter pills: `All`, `Instruments`, `Effects`, `Media`.
   - Categorized list with unique per-effect Phosphor icons and live cursor drag-and-drop (`216x42px` floating card ghost `draw_library_drag_ghost` showing target label, subtitle, and colored badge) dropping onto existing tracks, Idea preview slots, or empty track lane area to create a new track.
3. **Right Inspector (`src/views/inspector.rs`):** Default `252.0px` width, user-resizable via the left border handle across `180.0..=450.0px`.
   - **Channel:** Selected track/bus volume, pan, Mute/Solo/Arm/Monitor, capture input selector, and per-track/Master **Mix/Master Locks** (`Gain`, `EQ`, `Comp`, `Pan`).
   - **Effects:** Selected node insert list with bypass and quick selection.
   - **Routing:** Bus send toggles and **Sidechain Routes** list with one-click removal.
4. **Central Workspace Card (`BG_CANVAS` with `12.0px` outer margin):** Houses optional dismissible `Audio Engine` error banner / `status_toast`, stacked above the active workspace card (`Arrange`, `Ideas`, or `Mixing`).
5. **Bottom Dock (`src/views/bottom_dock.rs`):** Collapsible card (`285.0px` default height, `140.0px` min), separated from the workspace card by a `10.0px` draggable horizontal splitter.
   - Seven tabs: `Clip`, `Instrument`, `Effects`, `Harmony`, `Bass`, `Song`, `Rhythm`, plus the active context badge, `Cache` manager button, and close (`×`) button.

---

## 3. Core Workspace Behaviors

### Arrange & Ideas Timeline (`src/views/arrange.rs`)

- **Toolbar:** Tool switch (`Pointer` / `Pencil`), `Harmony` & `Chord map` launchers, `Tempo` lane visibility toggle, `Import` menu, `+ MIDI`, `+ Audio`, `+ Idea`, `Fuse Ideas` (`AnalyzeIdeaStack`), `+ Section`, timeline horizontal zoom controls, and `Snap` grid selector.
- **Sticky Top Header & Pinned Lanes (`212.0px` left column):**
  - `RULER` (`22.0px` height): Interactive beat/bar ruler; dragging across the ruler scrubs and highlights the range continuously.
  - `SECTIONS` (`23.0px` height): Draggable, edge-resizable, lockable song sections with `+ Sec` creation and right-click context menu.
  - `HARMONY` (`26.0px` height): Chord block timeline synced with `Chord Map` and double-click creation.
  - `TEMPO` (`34.0px` height when `show_tempo_lane` is enabled): Piecewise `Linear` / `Step` tempo curve evaluated against `Project::tempo_timeline()`, `+ Pt` header insertion at playhead, double-click point creation, draggable `(beat, BPM)` handles with automatic beat de-collision, and right-click curve switching / base-BPM reset / deletion.
- **Track Area Isolation & Scroll:** Track rows render flush (zero gap separation) inside an independent vertically scrolled viewport (`46.0px` default height, individually resizable `44.0..=220.0px` per track), keeping the ruler/sections/harmony/tempo header pinned at all times.
- **Collapsible Parameter Automation Sub-Lanes:** Tracks expand inline automation lanes for `Volume`, `Pan`, `Bus Sends`, and `FX Mix` (`Step`/`Linear`, double-click point insertion, handle dragging, `SongSection` binding/duplication sync, and right-click target management).
- **Live Track Peak Meters & Continuous Playhead:** Unbroken vertical `PLAYHEAD_RED` line spans from the ruler top to the bottom of the tracks viewport. Track headers show live lock-free stereo peaks when active (`Audio`/`Idea` armed or playback active). Supports `Ctrl + Mouse Wheel` cursor-anchored zoom, double-click empty MIDI lane to create a 1-bar clip, right-click lane context menu (including `Add New Idea Track`), clip body move + left/right edge trim, Idea stack `Fuse Ideas`, and `PAD` badges on external drum rack child sub-lanes.

### Mixing Console (`src/views/mixing.rs`)

- **Layout:** Horizontal scroll of vertical `144.0px` channel strips (`All` / `Tracks` / `Buses` filter), with the `Master` strip remaining accessible alongside `+ Bus` and `Mix Assistant`. Automated tracks/buses display an **`AUTO`** badge and automated fader markers.
- **Meter Truth Policy (`mixer_channel_meter`):**
  - `Master`: Displays live stereo output peaks (`audio.peak_left`, `audio.peak_right`).
  - `Tracks` & `Buses`: Display lock-free per-node stereo playback telemetry (`audio.channel_peaks`) when active; `Audio` & `Idea` tracks with `armed` or `monitor` active combine live input peaks (`audio.input_peak_channels` / `audio.input_peak`) matching mono/stereo capture routing.
  - Idle / unavailable fallback: Channels with neither live playback telemetry (`None`) nor armed/monitored input render empty meter rails and `"—"` (never faking telemetry from Master output).

### Bottom Dock Editors (`src/views/bottom_dock.rs`)

- **Clip (Piano Roll, String Roll & Raw Idea Editor):**
  - Default pitch span `C2..C6` (`piano_low_note = 36` to `piano_high_note = 84`, expandable up to `108`) with `16.0px` default row height (`11.0..=24.0px`) and `Ctrl + Mouse Wheel` cursor-anchored horizontal zoom (`20.0..=220.0 px/beat`).
  - **Tools & Marquee Selection:** `Pointer` mode supports note draw/move, reliable left/right edge duration trim, click-and-hold **marquee selection box** for multi-note selection, arrow keys (and `Shift + Up/Down` octaves) to nudge selected notes, `Ctrl+A` / `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+D`, and `String Roll` mode for mapped bass/guitar tracks.
  - **Audio & Idea Clips:** Inspect gain/offset/trim for Audio clips, assign/launch `Idea` preview instruments (`+ VST Preview`), and edit **Raw Ideas** in an interactive detected-note table (pitch audition, `DragValue` pitch, Hz & periodicity %, source-relative Start/Length/Velocity via `RawIdea::correct_note`, per-note lock, phrase locks, role selector, whole-take Lock, and validation banner).
- **Instrument:** Hosts `Noctave Synth` / `Noctave Drums` controls, searchable VST3 parameter groups, native editor window toggle, Freeze/Cache status, Drum Pad sub-lane banner (`Select Parent Drum Rack` + `Panic`), and External Drum Rack kit builder (`+ Add Pad` from `MAIN_PADS` + per-pad `Lane` navigation).
- **Effects (17 Native FX + VST3 Compact Stacked Cards):** Horizontal scroll of compact vertical effect cards (`304.0px` width, `216.0px` minimum height) stacked cleanly top-to-bottom across all **17** native effects (including `GuitarAmpCab` with `1x12 Combo` / `4x12 Stack` / `2x12 Open` / `1x15 Vintage` cabinet selectors and `Limiter` with a `4x True-Peak` oversampled toggle):
  1. Card header: bypass checkbox, slot index, track/effect title, presets, remove (`×`).
  2. Status/routing bar: `LL BYPASS` indicator during low-latency recording and **Sidechain** source selector with `Pre`/`Post` tap toggle for compatible compressor/VST3 inserts.
  3. Dedicated interactive effect visualizer (`draw_interactive_eq_graph`, `draw_reverb_waveform_params`, `draw_compressor_graph_params`, amp/cabinet tone-stack response plot, and saturation/drive/delay/chorus curves).
  4. Compact parameter knobs arranged cleanly below the plot.
- **Composition Tabs (`Harmony`, `Bass`, `Song`, `Rhythm`):**
  - **`Harmony`:** Key/mode, `Auto Key`, `Auto Modal` (`Dorian`, `Mixolydian`, `Lydian`), `creativity`, `bars_per_chord`, `include_parts`, `section`/range, multi-layer `source_ids`, Roman numeral & theory summary, and chord locks/transpose actions.
  - **`Bass`:** Humming Reference selector + `reference_strength` contour preview/status alongside register (`low_note`/`high_note`), `max_leap`, `color`, `fill`, `seed`, and `section`/range.
  - **`Song`:** Interactive **`Structure Curves:`** canvas (`Energy` & `Tension` draggable handles + section bands with Undo), `Counterpoint` toggle, `SectionDesign` sliders (`Tension`, `Complexity`, `Familiarity`, `Bass Act.`, `Drum Act.`, `Seed`), and `Generate Backing` / `Preview Accompaniment` / `Apply Accompaniment`.
  - **`Rhythm`:** `source`, `target`, `strength`, `chaos`, `humanize`, `swing`, `seed`, onset hit-class & burst editor, drum lane/bar lock controls, and `Reset Rhythm Edits`.

---

## 4. Modal Dialogs (`src/views/modals.rs`)

Eight themed floating `egui::Window` dialogs share `theme::main_card_frame()`:

1. **Audio & MIDI Settings:** Driver/device/sample-rate/buffer configuration, `Playback Safety Buffer` (`0..=4`), recording-locked `Record Compensation Offset (ms)` (`-MAX_OFFSET_MS..=MAX_OFFSET_MS` + `Reset`), **`Loopback Calibration:`** (`Measure Loopback` / `Cancel Test`), input channel calibration, and MIDI input device selection.
2. **Chromatic Tuner:** Live pitch/cents dial, reference calibration (`A4`), and detected note display.
3. **Interactive Chord Map:** Diatonic/borrowed harmony palette, progression builder, and preview controls.
4. **AI Stem Separation:** Stem job launcher, progress bar, and **Import Results to Project** (`ImportSeparationResults`).
5. **Audio -> MIDI Transcription:** Monophonic/polyphonic transcription launcher and confidence summary.
6. **Mix & Master Assistant:** Target analysis, `Auto-Mix` and `Master` candidate previews, `Reference Track` (`Load Reference...`, `Match Strength:`, 8-band spectrum, `LUFS`, `Peak`, `True Peak`, `Crest`, `Width`), per-track & Master `MixLocks`/`MasterLocks`, `Stop Preview`, `Apply`, `Reset`, and per-change checkboxes (`master_selected_changes`).
7. **Cache Manager:** Render cache audit, size stats, **`Granularity:`** selector (`CacheGranularity::ALL` — track vs clip/section), and safe stale cache reclamation.
8. **Keyboard Shortcuts & Help:** Two-column quick reference table synchronized with `src/views/mod.rs::handle_shortcuts`.
