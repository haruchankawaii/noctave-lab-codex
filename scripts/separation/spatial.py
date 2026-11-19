"""Conservative stereo pan groups after instrument-category separation.

This is an optional amplitude-panned, sparse time-frequency model, not a claim
to identify performers. It follows the spatial clustering idea of DUET/ADRess;
it is deliberately not a reproduction of either published implementation.
Shared bins, diffuse/reverberant energy and weak evidence remain unassigned.
All masks multiply BOTH original complex channels, preserving their phase and
stereo ratio; no output is a soloed or repanned input channel.

Primary references:
https://www.ee.columbia.edu/~dpwe/papers/YilR02-bsstfm.pdf
https://arrow.tudublin.ie/argcon/35/
"""
from __future__ import annotations

from dataclasses import asdict, dataclass
import math
from types import MappingProxyType

import numpy as np
from scipy import fft, ndimage, signal

SPATIAL_VERSION = "1.0.0"
SPATIAL_CONFIG = MappingProxyType({
    "fft_frames": 2048,
    "hop_frames": 512,
    "batch_frames": 256,
    "histogram_bins": 101,
    "min_pan_separation": 0.30,
    "pan_radius": 0.09,
    "min_coherence": 0.96,
    "min_peak_fraction": 0.10,
    "min_overlap_seconds": 0.20,
    "min_support_seconds": 0.60,
    "min_coherent_fraction": 0.35,
    "max_duration_seconds": 1800,
    "max_trace_bins": 256,
})
_NFFT = SPATIAL_CONFIG["fft_frames"]
_HOP = SPATIAL_CONFIG["hop_frames"]
_BATCH = SPATIAL_CONFIG["batch_frames"]
_BINS = SPATIAL_CONFIG["histogram_bins"]
_CENTERS = np.linspace(-1.0, 1.0, _BINS)
_WINDOW = np.sqrt(signal.windows.hann(_NFFT, sym=False)).astype(np.float32)
_EPS = np.finfo(np.float32).tiny


@dataclass(frozen=True)
class SpatialCandidate:
    pan: float
    confidence: float
    energy_fraction: float
    support_seconds: float
    overlap_seconds: float
    pan_spread: float
    trace: tuple[dict, ...]


@dataclass(frozen=True)
class SpatialAnalysis:
    candidates: tuple[SpatialCandidate, ...]
    report: dict


@dataclass
class SpatialInstance:
    audio: np.ndarray
    candidate: SpatialCandidate


@dataclass
class SpatialSplit:
    instances: tuple[SpatialInstance, ...]
    remainder: np.ndarray
    report: dict


def _cancel(check_cancel):
    if check_cancel is not None:
        check_cancel()  # Caller exception, including engine.Cancelled, propagates.


def _progress(callback, percent, message):
    if callback is not None:
        callback(float(np.clip(percent, 0.0, 100.0)), message)


def _validate(samples, sample_rate, check_cancel=None):
    if not isinstance(samples, np.ndarray) or samples.ndim != 2 or samples.shape[1] != 2:
        raise ValueError("Spatial grouping needs an n-by-2 stereo array")
    if samples.dtype.kind != "f" or samples.dtype.itemsize > 8:
        raise ValueError("Spatial grouping needs floating-point audio")
    if isinstance(sample_rate, bool) or not isinstance(sample_rate, (int, np.integer)) or not 8000 <= sample_rate <= 192000:
        raise ValueError("Spatial sample rate must be between 8000 and 192000")
    if len(samples) == 0 or len(samples) > sample_rate * SPATIAL_CONFIG["max_duration_seconds"]:
        raise ValueError("Spatial grouping supports positive audio up to 30 minutes")
    for start in range(0, len(samples), 65536):
        _cancel(check_cancel)
        block = samples[start:start + 65536]
        if not np.isfinite(block).all() or np.max(np.abs(block), initial=0) > 10000:
            raise ValueError("Spatial audio must be finite with magnitude at most 10000")


def _chunks(samples, check_cancel=None):
    """At most 260 FFT frames resident, independent of the song duration.

    sqrt-Hann analysis/synthesis at quarter hops has COLA weight exactly two.
    Negative starts plus final partial windows cover both waveform boundaries.
    Two context frames on either side make coherence batch-boundary invariant.
    """
    starts = np.arange(-_NFFT + _HOP, len(samples), _HOP, dtype=np.int64)
    for batch in range(0, len(starts), _BATCH):
        _cancel(check_cancel)
        first = max(0, batch - 2)
        end = min(len(starts), batch + _BATCH + 2)
        selection = starts[first:end]
        beginning = int(selection[0])
        finish = int(selection[-1]) + _NFFT
        block = np.zeros((finish - beginning, 2), np.float32)
        low, high = max(0, beginning), min(len(samples), finish)
        block[low - beginning:high - beginning] = samples[low:high]
        frames = np.lib.stride_tricks.sliding_window_view(block, _NFFT, axis=0)[::_HOP]
        frames = np.moveaxis(frames, -1, 1)
        spectrum = fft.rfft(frames * _WINDOW[None, :, None], axis=1, workers=1)
        core_start = batch - first
        core_end = min(batch + _BATCH, len(starts)) - first
        yield starts[batch:batch + _BATCH], spectrum, slice(core_start, core_end), batch / len(starts)


def _features(spectrum, sample_rate, core):
    left, right = spectrum[:, :, 0], spectrum[:, :, 1]
    ll = np.abs(left) ** 2
    rr = np.abs(right) ** 2
    cross = left * right.conj()
    # A single STFT point always has unit instantaneous coherence. Local
    # cross-spectrum averaging is essential to reject diffuse stereo energy.
    avg_ll = ndimage.uniform_filter(ll, size=(5, 3), mode="nearest")
    avg_rr = ndimage.uniform_filter(rr, size=(5, 3), mode="nearest")
    avg_cross_real = ndimage.uniform_filter(cross.real, size=(5, 3), mode="nearest")
    denominator = np.sqrt(np.maximum(avg_ll * avg_rr, _EPS))
    coherence = np.clip(avg_cross_real / denominator, -1.0, 1.0)[core]
    ll, rr, cross = ll[core], rr[core], cross[core]
    power = ll + rr
    pan = (4.0 / np.pi * np.arctan2(np.sqrt(rr), np.sqrt(ll)) - 1.0).astype(np.float32)
    instantaneous_phase = cross.real / np.sqrt(np.maximum(ll * rr, _EPS))
    # Hard panned, single-channel points cannot furnish a phase estimate.
    # They are accepted only near an endpoint, with the same two-peak checks.
    hard = (np.minimum(ll, rr) <= power * 1e-8) & (np.abs(pan) > 0.995)
    reliable = ((coherence >= SPATIAL_CONFIG["min_coherence"]) & (instantaneous_phase > 0.97)) | hard
    frequencies = fft.rfftfreq(_NFFT, 1.0 / sample_rate)
    reliable &= (frequencies >= 80.0)[None, :] & (frequencies <= min(16000, sample_rate * 0.46))[None, :]
    reliable &= power >= np.maximum(power.max(axis=1, keepdims=True) * 1e-4, 1e-14)
    return pan, power, reliable, coherence


def _histogram(pan, power, reliable):
    bins = np.clip(np.rint((pan + 1.0) * (_BINS - 1) / 2.0), 0, _BINS - 1).astype(np.int16)
    return np.bincount(bins[reliable], weights=power[reliable], minlength=_BINS).astype(np.float64)


def _trace_grid(frames, sample_rate):
    """Bound evidence metadata without changing frame-level support decisions."""
    duration = frames / sample_rate
    count = min(SPATIAL_CONFIG["max_trace_bins"], max(1, math.ceil(duration / 0.25)))
    seconds = max(0.25, duration / count)
    return count, seconds


def analyze_stereo_instances(samples, sample_rate, *, progress=None, check_cancel=None):
    """Find two well-supported, temporally concurrent stable pan groups.

    An empty result is the expected answer for mono, a single moving source,
    unresolved unisons, similar pans, diffuse stereo, or insufficient evidence.
    Pan is an equal-power amplitude coordinate, not an acoustic angle.
    """
    _validate(samples, sample_rate, check_cancel)
    histogram = np.zeros(_BINS, np.float64)
    total_energy = 0.0
    for _, spectrum, core, fraction in _chunks(samples, check_cancel):
        pan, power, reliable, _ = _features(spectrum, sample_rate, core)
        histogram += _histogram(pan, power, reliable)
        total_energy += float(power.sum(dtype=np.float64))
        _progress(progress, fraction * 45, "Measuring stable stereo positions")
    coherent_energy = float(histogram.sum())
    coherent_fraction = coherent_energy / max(total_energy, _EPS)
    report = {"algorithm_version": SPATIAL_VERSION, "candidate_count": 0,
              "coherent_energy_fraction": float(coherent_fraction),
              "reason": "Insufficient evidence for two stable concurrent pan groups",
              "histogram": [{"pan": float(p), "fraction": float(e / max(coherent_energy, _EPS))}
                            for p, e in zip(_CENTERS, histogram)],
              "limitations": ["Estimated pan groups do not prove separate performers",
                              "Shared frequencies and diffuse/reverberant energy remain unassigned",
                              "Identical or similarly panned sources cannot be distinguished"]}
    if coherent_fraction < SPATIAL_CONFIG["min_coherent_fraction"]:
        _progress(progress, 100, "Diffuse or ambiguous stereo retained as one source")
        return SpatialAnalysis((), report)
    smoothed = ndimage.gaussian_filter1d(histogram, 1.0, mode="nearest")
    peaks, _ = signal.find_peaks(np.r_[0.0, smoothed, 0.0],
                                 prominence=max(float(smoothed.max()) * 0.15, _EPS), distance=8)
    peaks = peaks - 1
    peaks = sorted((int(p) for p in peaks if 0 <= p < _BINS), key=lambda p: (-smoothed[p], p))
    pair = None
    for first in peaks:
        for second in peaks:
            if first >= second or _CENTERS[second] - _CENTERS[first] < SPATIAL_CONFIG["min_pan_separation"]:
                continue
            # A broad distribution with random local maxima is not two sources.
            valley = smoothed[first:second + 1].min()
            if valley > min(smoothed[first], smoothed[second]) * 0.45:
                continue
            pair = (first, second)
            break
        if pair is not None:
            break
    if pair is None:
        _progress(progress, 100, "One stereo position retained without an artificial split")
        return SpatialAnalysis((), report)
    centers = []
    for peak in pair:
        selected = np.abs(_CENTERS - _CENTERS[peak]) <= SPATIAL_CONFIG["pan_radius"]
        mass = float(histogram[selected].sum())
        center = float(np.sum(histogram[selected] * _CENTERS[selected]) / max(mass, _EPS))
        spread = float(np.sqrt(np.sum(histogram[selected] * (_CENTERS[selected] - center) ** 2) / max(mass, _EPS)))
        if mass / max(coherent_energy, _EPS) < SPATIAL_CONFIG["min_peak_fraction"] or spread > 0.055:
            _progress(progress, 100, "Weak or unstable position retained in the parent source")
            return SpatialAnalysis((), report)
        centers.append((center, mass / coherent_energy, spread))
    support = np.zeros(2, np.int64)
    overlap = 0
    trace_bins, trace_seconds = _trace_grid(len(samples), sample_rate)
    trace_energy = np.zeros((trace_bins, 2), np.float64)
    trace_totals = np.zeros(trace_bins, np.float64)
    for starts, spectrum, core, fraction in _chunks(samples, check_cancel):
        pan, power, reliable, _ = _features(spectrum, sample_rate, core)
        total = power.sum(axis=1, dtype=np.float64)
        frame_energy = []
        for center, _, _ in centers:
            selected = reliable & (np.abs(pan - center) <= SPATIAL_CONFIG["pan_radius"])
            frame_energy.append((power * selected).sum(axis=1, dtype=np.float64))
        frame_energy = np.stack(frame_energy, axis=1)
        active = frame_energy > np.maximum(total[:, None] * 0.035, 1e-8)
        inside = (starts + _NFFT // 2 >= 0) & (starts + _NFFT // 2 < len(samples))
        active &= inside[:, None]
        support += active.sum(axis=0)
        overlap += int(np.all(active, axis=1).sum())
        bins = np.clip(((starts + _NFFT // 2) / sample_rate / trace_seconds).astype(int), 0, trace_bins - 1)
        np.add.at(trace_energy, bins[inside], frame_energy[inside])
        np.add.at(trace_totals, bins[inside], total[inside])
        _progress(progress, 45 + fraction * 55, "Checking concurrent stereo position evidence")
    seconds = _HOP / sample_rate
    overlap_seconds = overlap * seconds
    report["overlap_seconds"] = overlap_seconds
    if overlap_seconds < SPATIAL_CONFIG["min_overlap_seconds"] or np.min(support) * seconds < SPATIAL_CONFIG["min_support_seconds"]:
        report["reason"] = "Positions do not have sufficient concurrent independent support"
        _progress(progress, 100, "Sequential or weak stereo motion retained as one source")
        return SpatialAnalysis((), report)
    candidates = []
    for index, (center, fraction, spread) in enumerate(centers):
        # Heuristic evidence score, intentionally below certainty. It is not a
        # calibrated probability of instrument or performer identity.
        confidence = min(0.95, 0.55 + min(fraction, 0.35) * 0.55 + min(overlap_seconds, 4.0) * 0.025)
        trace = tuple({"start_seconds": bin_index * trace_seconds,
                       "duration_seconds": min(trace_seconds, len(samples) / sample_rate - bin_index * trace_seconds),
                       "energy_fraction": float(energy / max(trace_totals[bin_index], _EPS))}
                      for bin_index, energy in enumerate(trace_energy[:, index])
                      if energy / max(trace_totals[bin_index], _EPS) > 0.035)
        candidates.append(SpatialCandidate(center, confidence, fraction,
                                           float(support[index] * seconds), overlap_seconds, spread, trace))
    report.update(candidate_count=2, reason="Two stable concurrently supported stereo pan groups",
                  candidates=[asdict(candidate) for candidate in candidates])
    _progress(progress, 100, "Two estimated stereo positions supported")
    return SpatialAnalysis(tuple(candidates), report)


def _allocate(allocator, name, shape):
    audio = np.zeros(shape, np.float32) if allocator is None else allocator(name, shape, np.float32)
    if not isinstance(audio, np.ndarray) or audio.shape != shape or audio.dtype != np.float32 or not audio.flags.writeable:
        raise ValueError("Spatial allocator must return a writable float32 array of the requested shape")
    audio.fill(0)
    return audio


def _energy(audio, check_cancel=None):
    total = 0.0
    for start in range(0, len(audio), 65536):
        _cancel(check_cancel)
        block = audio[start:start + 65536].astype(np.float64)
        total += float(np.sum(block * block))
    return total


def split_stereo_instances(samples, sample_rate, analysis=None, *, max_instances=2,
                           progress=None, check_cancel=None, allocator=None, name="spatial"):
    """Return stereo estimates and exact unassigned remainder.

    An optional allocator(name, shape, dtype) can return job-owned numpy memmaps
    for long songs. Only chunk-sized STFT/work arrays are resident regardless of
    duration. Complete outputs are necessarily song-sized arrays or memmaps.
    """
    _validate(samples, sample_rate, check_cancel)
    if isinstance(max_instances, bool) or not isinstance(max_instances, int) or max_instances not in (1, 2):
        raise ValueError("A category supports one retained source or two spatial estimates")
    analysis = analysis or analyze_stereo_instances(samples, sample_rate, check_cancel=check_cancel)
    if len(analysis.candidates) != 2 or max_instances == 1:
        _progress(progress, 100, "Parent source retained")
        return SpatialSplit((), samples, dict(analysis.report, split=False))
    candidates = analysis.candidates
    outputs = [_allocate(allocator, f"{name}-{index}", samples.shape) for index in range(2)]
    for starts, spectrum, core, fraction in _chunks(samples, check_cancel):
        pan, _, reliable, coherence = _features(spectrum, sample_rate, core)
        spectrum = spectrum[core]
        distances = np.stack([np.abs(pan - candidate.pan) for candidate in candidates], axis=0)
        nearest = distances.argmin(axis=0)
        for index, output in enumerate(outputs):
            distance = distances[index]
            # Ambiguous points stay in the remainder; no forced allocation of
            # shared unisons or spectrally overlapping incoherent bins.
            mask = np.clip(1.0 - distance / SPATIAL_CONFIG["pan_radius"], 0.0, 1.0)
            mask *= reliable & (nearest == index)
            mask *= np.clip((coherence - 0.85) / 0.15, 0.0, 1.0) + (np.abs(pan) > 0.995)
            np.clip(mask, 0, 1, out=mask)
            frames = fft.irfft(spectrum * mask[:, :, None], n=_NFFT, axis=1, workers=1)
            frames *= (_WINDOW * 0.5)[None, :, None]
            for start, frame in zip(starts, frames):
                low, high = max(0, int(start)), min(len(samples), int(start) + _NFFT)
                if high > low:
                    output[low:high] += frame[low - start:high - start]
        _progress(progress, fraction * 100, "Resynthesizing stereo estimates and preserving uncertain audio")
    remainder = _allocate(allocator, f"{name}-unassigned", samples.shape)
    for start in range(0, len(samples), 65536):
        _cancel(check_cancel)
        end = start + 65536
        remainder[start:end] = samples[start:end] - outputs[0][start:end] - outputs[1][start:end]
    assigned_power = [_energy(output, check_cancel) for output in outputs]
    report = dict(analysis.report, split=True, output_energy=assigned_power,
                  uncertain_energy=_energy(remainder, check_cancel),
                  parent_energy=_energy(samples, check_cancel),
                  uncertain_audio="Preserved in residual, not labelled as another instrument")
    _progress(progress, 100, "Stereo estimates ready; uncertain audio retained")
    return SpatialSplit(tuple(SpatialInstance(audio, candidate) for audio, candidate in zip(outputs, candidates)), remainder, report)


def split_streams(estimates, labels, sample_rate, max_streams=5, *, check_cancel=None,
                  progress=None, allocator=None):
    """Globally budget categories plus supported stereo groups (not residual).

    Returns (streams, ambiguous_remainder, report). A split replaces its parent
    category with two spatial groups, using one extra identified stream. The
    unassigned remainder belongs in the existing residual. Unsplit category
    arrays are retained byte-for-byte, never forced to satisfy the budget.
    """
    if (len(estimates) != len(labels) or not 1 <= len(labels) <= 4
            or any(label not in ("vocal", "piano", "flute", "strings") for label in labels)
            or len(set(labels)) != len(labels)):
        raise ValueError("Spatial grouping requires one to four distinct labelled categories")
    if isinstance(max_streams, bool) or not isinstance(max_streams, int) or not len(labels) <= max_streams <= 5:
        raise ValueError("The identified stream budget must include every category and be at most five")
    shape = estimates[0].shape
    if any(estimate.shape != shape for estimate in estimates):
        raise ValueError("Spatial categories must have identical stereo frame counts")
    analyses = []
    for index, (label, samples) in enumerate(zip(labels, estimates)):
        _cancel(check_cancel)
        analysis = analyze_stereo_instances(samples, sample_rate, check_cancel=check_cancel,
            progress=lambda value, message, index=index: _progress(progress, (index + value / 100) / len(labels) * 70, message))
        analyses.append(analysis)
    ranked = sorted((index for index, analysis in enumerate(analyses) if len(analysis.candidates) == 2),
                    key=lambda index: (-min(candidate.confidence * candidate.energy_fraction for candidate in analyses[index].candidates), index))
    chosen = set(ranked[:max_streams - len(labels)])
    ambiguous = _allocate(allocator, "spatial-unassigned-total", shape)
    streams = []
    reports = {}
    for index, (label, samples, analysis) in enumerate(zip(labels, estimates, analyses)):
        _cancel(check_cancel)
        if index not in chosen:
            streams.append({"label": label, "parent_label": label, "samples": samples,
                            "instance_id": None, "pan": None, "confidence": None,
                            "spatial_role": None, "status": "estimate"})
            reports[label] = dict(analysis.report, split=False,
                                  budget_retained=len(analysis.candidates) == 2)
            continue
        result = split_stereo_instances(samples, sample_rate, analysis, check_cancel=check_cancel,
            allocator=allocator, name=f"spatial-{index}",
            progress=lambda value, message, index=index: _progress(progress, 70 + (index + value / 100) / len(labels) * 30, message))
        ambiguous += result.remainder
        for ordinal, instance in enumerate(result.instances):
            candidate = instance.candidate
            role = "left" if candidate.pan < -0.1 else "right" if candidate.pan > 0.1 else "center"
            streams.append({"label": label, "parent_label": label, "samples": instance.audio,
                            "instance_id": f"{label}-{role}-{ordinal + 1}", "pan": candidate.pan,
                            "confidence": candidate.confidence, "spatial_role": role,
                            "status": "spatial-estimate"})
        reports[label] = result.report
    report = {"algorithm_version": SPATIAL_VERSION, "configuration": dict(SPATIAL_CONFIG),
              "max_identified_streams": max_streams, "identified_streams": len(streams),
              "split_categories": [labels[index] for index in sorted(chosen)],
              "categories": reports,
              "confidence_meaning": "Heuristic stereo-position evidence, not a calibrated identity probability"}
    _progress(progress, 100, "Stereo position grouping complete")
    return streams, ambiguous, report
