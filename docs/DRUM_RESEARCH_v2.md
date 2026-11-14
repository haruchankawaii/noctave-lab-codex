# Acoustic drum revision research

This note records the primary-source research and analysis-only acoustic
measurements used to guide the revision of Noctave Drums after version 0.12.0.
The measurements are engineering targets and listening references. They do
not certify that a synthesized kit is indistinguishable from a recording.

## Primary acoustic and synthesis references

- [Skare and Abel, DAFx 2019](https://dafx.de/paper-archive/2019/DAFx2019_paper_48.pdf):
  cymbal wash requires much denser modal spectra than pitched percussion;
  their implementation allocates more than 2,000 modes per cymbal. They
  observe delayed high-frequency development around 100–300 ms and explore
  velocity-dependent mode sets and coupling. Cymbal geometry includes distinct
  bell, bow and edge regions rather than a uniform plate.
- [Poirot, Bilbao and Kronland-Martinet, 2024](https://link.springer.com/article/10.1186/s13636-024-00358-2):
  coupled resonant filters can represent delayed transfer of energy between
  spectral components efficiently. Randomized transfers can improve
  plausibility. The authors distinguish this perceptual model from a complete
  physical simulation.
- [Dahl, KTH 1997, *Spectral changes in the tom-tom related to striking force*](https://www.speech.kth.se/qpsr/1997/1997_38_1_059-065.pdf):
  two heads and enclosed air produce coupled low mode pairs. Published
  examples include tom 101/191 Hz with another mode at 179 Hz, snare 183/327
  and 275/344 Hz, and bass drum 44/104 and 76/82 Hz. A strong tom strike can
  temporarily raise a 110 Hz body by about 20 Hz. Stick contact, strike
  position and velocity change spectral excitation, not just amplitude.
- [Bilbao, 2010, *Numerical Experiments with Coupled Membranes and the Snare Mechanism*](https://www2.ph.ed.ac.uk/~sbilbao/CFApaper.pdf):
  a snare is a coupled stick, two-head, air-cavity and wire collision system.
  Independent membrane oscillators plus an unrelated white-noise tail omit
  important interactions.
- [Schmalfuß, Neupert and Kessler, DAFx 2020](https://dafx.de/paper-archive/2020/proceedings/papers/DAFx2020_paper_64.pdf):
  a compact nonlinear resonator network provides an efficient snare approach.
  The model uses cascaded delay lines and rotations, with filtered random
  modulation for wire rattle and transient tension changes. It is useful
  evidence for a low-CPU strategy, not a supplied Noctave implementation.
- [Shier et al., Forum Acusticum 2023](https://dael.euracoustics.org/confs/fa2023/data/articles/001093.pdf):
  percussion reconstruction benefits from handling transient, time-varying
  inharmonic partials and noise as separate components. Their learned
  transient implementation is not required by Noctave's procedural engine.
- [SABIAN's Power Bell Ride description](https://sabian.com/product/22158xb-aax-power-bell-ride-br/)
  and the [Virtuosity Drums articulation list](https://versilian-studios.com/virtuosity-drums/)
  provide manufacturer/developer references for a ride with different bow and
  bell articulations. A clickable kit should show one ride with a central bell
  hit area, while retaining separate MIDI notes 51 and 53.

## Analysis-only recording provenance

[Virtuosity Drums](https://versilian-studios.com/virtuosity-drums/) was recorded
by Versilian Studios and Karoryfer Samples, performed by Austin McMahon on a
real jazz kit. The developer declares the recordings CC0. The
[pinned repository license](https://raw.githubusercontent.com/sfzinstruments/virtuosity_drums/9f04cf9a734527edfbb0a4eee1f674e45bbf71bc/LICENSE)
is CC0 1.0 Universal.

Repository revision: `9f04cf9a734527edfbb0a4eee1f674e45bbf71bc`.
Thirty-six isolated FLAC recordings were selected: low/medium/high existing
velocity layers for kick close and overhead, snare mid and close, low/high tom,
closed/open/pedal hat, crash, ride bow and ride bell. Download total:
19,426,032 bytes. Mid microphone is used for most families; it has a naturally
rolled-off upper response. Room, stand and pedal noises are present in some
quiet hat recordings. One jazz kit cannot define all acoustic drum timbres.

Local analysis is reproducible with Python 3.12, NumPy, SciPy, Requests and
FFmpeg/FFprobe:

```powershell
python scripts/drum_reference_analysis.py
```

The ignored `.validation/drum-v2-references/manifest-and-metrics.json` records
every original path, pinned raw URL, velocity layer, file size, SHA-256 and
measurement. `.validation/drum-v2-references/LICENSE-CC0.txt` preserves the
verified license. Reference audio remains analysis-only and is not bundled
into the synthesizer or used for sample playback. The numerical results below
are our measurements, rather than claims made by the reference-library author.

The tracked analyzer is import-safe: importing it does not download or write
anything. Downloads are pinned to the revision above, file sizes are checked,
and SHA-256 is recorded for every file. Use `--output` to choose a different
analysis-only directory.

For same-setting isolated old/new renders named
`piece-00-velocity-1.wav` through `piece-11-velocity-3.wav`:

```powershell
python scripts/drum_compare.py --v1 .validation/drum-v2-comparison/v1-isolated --v2 .validation/native-drums-v2/isolated --references .validation/drum-v2-references/manifest-and-metrics.json --output .validation/drum-v2-comparison/metrics.json --audition .validation/drum-v2-comparison/rms-matched-ab.wav
```

The comparison reports attack/body/tail bands, centroids, peaks and relative
decays for each piece and velocity. It deliberately has no acoustic-realism
score. For audition, the hard hit from each version occupies three seconds,
old first, revised second. The pair is RMS matched over its first 1.5 seconds,
then receives common attenuation to keep peaks below 0.85. Thirty-six source
renders are required from each engine; a stitched groove is not an isolated
baseline because previous cymbal tails contaminate later hits. This subset
contains no direct rim or middle-tom reference.
Output paths are checked before audio is read: neither the report nor audition
may overwrite an input WAV or reference manifest, and the two outputs must
name different files.

## Measurement method and findings

FLAC is decoded at its source rate, channels are averaged, and DC is removed.
Onset is estimated with a 1 ms RMS envelope at 8% of its maximum, backed up
2 ms. A 5 ms RMS envelope locates bloom and first decay crossings. Hann STFT
measurements separately examine attack 0–40 ms, body 15–300 ms and tail
300–1500 ms. Body spectra use up to 8,192 samples per window with 75% overlap.
Centroids below are power-weighted; they must not be compared to a
magnitude-weighted centroid. Spectral peaks are approximate, with finite FFT
resolution and room/microphone influence.

- **Kick:** the hard close-mic recording peaks after about 5 ms and drops
  10/20/30 dB at approximately 100/165/230 ms. Its strongest body is around
  88 Hz, with weaker 146 and 223 Hz components. The corresponding overhead
  emphasizes 152 and 223 Hz more strongly. An audible low-mid punch layer,
  short beater contact and velocity-dependent tension relaxation can improve
  translation without turning the low body into a prolonged sub-bass sine.
- **Snare:** close-mic hard-hit body peaks near 223, 334, 486, 551 and 838 Hz.
  Its body power centroid is approximately 1.76 kHz, compared with 383 Hz in
  the early attack. Energy develops from head impact into brighter wire
  response. Body bands 200–500 Hz / 500–1000 Hz / 1–2 kHz / 2–4 kHz / 4–8 kHz
  contain approximately 39% / 18% / 12% / 13% / 13% of measured energy. The
  mid-mic hard hit peaks near 10 ms and drops 10/20/30 dB at 35/95/145 ms.
  This supports separating low head body, short crack and responsive wire
  collisions instead of a loud static hiss.
- **Toms:** low tom has a dominant 111–117 Hz body and a significant 193 Hz
  component; high tom has a dominant 182 Hz body with components near
  287–293, 545–557 and 680–686 Hz. The low tom hard hit drops 10/20 dB around
  105/195 ms but retains a quieter pitched tail. High-tom body energy is
  mostly below 1 kHz. A broad short impact followed by a strongly weighted
  fundamental is acoustic behavior; a bare sine attack is the problem.
- **Closed hat:** the hard hit has strong 4–8 kHz and 8–16 kHz energy and many
  densely spaced peaks. Approximately 37% / 19% of body energy lies in these
  two bands. Quiet low-frequency stand/room modes are not desired synthesis
  targets. The hard hit drops 10/20/30 dB at 115/190/285 ms.
- **Open hat:** the hard hit blooms over about 100 ms. Broad metallic energy
  coexists with body around 560–1030 Hz and strong clusters around 3.4, 4.4
  and 4.9 kHz. It drops 10/20/30 dB at approximately 355/870/1600 ms. The
  short choked articulation and open tail require distinct damping.
- **Crash:** soft/medium/hard power centroids are approximately
  1.49/2.28/3.60 kHz. The hard hit's RMS maximum is around 225 ms, versus
  40–55 ms for the other selected hits. Strong hard-hit clusters near
  3.0–3.2 and 4.8–5.3 kHz grow above low body around 410–434 Hz. Hard-hit
  decay crosses 10/20/30 dB at approximately 815/1645/2650 ms.
- **Ride bow:** the hard body contains low modes around 381–510 Hz and
  strong peaks near 2168, 2349, 2994 and 3463 Hz. Its attack centroid is much
  higher than its later tail. Stick definition and evolving wash should have
  separate amplitudes and lifetimes.
- **Ride bell:** selected body peaks fall mainly in the 2–5 kHz region:
  roughly 2063/2098, 2344–2350, 2953–2959, 3264–3387, 3703 and 4811–4834 Hz.
  Which peak dominates changes with strike strength. The hard-hit body has
  about 74% of its energy in 2–4 kHz and 17% in 4–8 kHz, with only about
  1% below 500 Hz. Its RMS maximum is around 5 ms. This is a focused metallic
  ping with a quieter shared cymbal response, rather than a low gong.

The simple fitted T60 values in the local JSON are diagnostic only: beating,
bloom, room reflections and noise can make a straight-line fit misleading.
The first decay crossings and temporal spectra are more useful targets.

## Practical revision priorities

The original 0.12.0 engine's 32 widely spaced cymbal partials, one colored
noise wash and one global decay cannot supply the measured density and
changing band balance. Merely changing an equalizer or preset would preserve
the same metallic whistle/hiss texture. A practical CPU-only revision should
use a much denser modal bank, clustered body/ping resonances, separate stick
contact, and multiple diffuse bands with independent bloom and decay.
Velocity should change their relative excitation. Mode density alone does
not guarantee acoustic realism.

Toms and snare should use coupled low-head resonances and a richer short
contact response, with upper modes decaying faster than the low body. Snare
wires need an excitation tied to head motion, with short resonant contact
bursts. Kick needs low-mid impact as well as low body. Separate bow and bell
excitation weights should share one ride's frequency family. All engine
changes should retain bounded state, allocation-free rendering, stable
velocity extremes, repeatable tests and live-playable CPU load.

Acceptance should include isolated soft/hard hits and full grooves, before/
after listening, peak/decay and band-balance checks, and dense late cymbal
spectra. A passing engineering test establishes stability or a particular
measured property; the user still judges acoustic character by listening.

## Implemented in 0.13.0

The revision uses up to 256 independently damped cymbal modes with a fixed
structure-of-arrays bank and an SSE2 path on x86-64. Separate stick, plate
and diffuse-band envelopes let upper crash wash develop later than its lower
body. Hats, ride and bell use their own excitation and damping. These are
modal and envelope approximations, rather than the nonlinear plate simulation
in the research papers. Ride bow and bell share frequency geometry, while
each MIDI strike retains its own ringing voice.

Head/air measurements inform the drum mode frequencies and lifetimes;
the engine does not dynamically solve membrane/air coupling. Kick adds short
low-mid impact and a stronger beater transient. Snare preserves lower head
and shell resonances alongside contact packets driven by head movement;
multiple filtered bands supply the wire response. Its balance regression
checks both missing body and missing wire, as well as excessive upper hiss.

The final fixtures include 36 independent dry soft/medium/hard strikes,
ten kit grooves and the editable source MIDI. The comparison script uses
the original 0.12.0 isolated renders and identical settings, plus a shared
RMS-matched A/B audition. Final release measurements and build verification
are recorded in [implementation status](IMPLEMENTATION_STATUS.md). The
analysis-only acoustic recordings are excluded from the package.
