# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
"""Write the golden vectors for fertilization-sonification from the reference implementation.

Nothing here calls the Rust code. The oracle is the project's earlier Python
piece, `genesis_sonification.py`, kept in its own shape (one function per
movement that writes the score and adds sound to that movement's buffer, then
the movements joined with gaps, reverb, a fade and normalisation), with the
changes this repository documents. It has four parts.

1. Code of the earlier toolkit, copied: `lifesound.py` (oscillators, envelopes,
   the instruments, pink noise, the box filter, reverb, pan, mix_into,
   normalize, write_wav) with the documented changes of the released
   libraries (a pure-Python SplitMix64 in place of numpy's generator, ln 1000
   in `exp_decay`, Box-Muller normal numbers, no 1e-12 inside the RMS), and
   `egg_models.py` (spike times, the calcium trace, zinc sparks, the CaMKII
   decoder, activation events) with SplitMix64.
2. The measured values, typed here from the records of
   biological-rhythms-dataset v0.1.1 (the records of v0.1.2, which the crate reads, are the same),
   each with its claim id and DOI. The Rust
   crate reads them through that crate's API; a retyped number that disagreed
   would show up as a failing vector.
3. An independent Python version of the part of sonification-core the piece
   uses, written from its documentation: the mapping grammar (`sonify`), the
   render of events and the manifest with the SHA-256 of its WAV file (written
   with Python's `wave`, hashed with `hashlib`).
4. The piece itself, movement by movement.

Run with numpy installed:

    python vectors/generate.py
"""

from __future__ import annotations

import csv
import hashlib
import io
import json
import math
import re
import wave
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
CARGO = (HERE.parent / "Cargo.toml").read_text(encoding="utf-8")
SONIFICATION_CORE = re.search(r'^sonification-core = "=([^"]+)"', CARGO, re.M)[1]
CLOSE = {"rel": 1e-9, "abs": 1e-9}


def write(name: str, description: str, cases: list[dict], tolerance: dict | None = None) -> None:
    doc = {"schema": "golden-vectors@1", "description": description, "cases": cases}
    if tolerance:
        doc["tolerance"] = tolerance
    text = json.dumps(doc, separators=(",", ":"), ensure_ascii=False)
    (HERE / f"{name}.json").write_text(text + "\n", encoding="utf-8", newline="\n")


# signal-core's random number generator, ported -------------------------------------------------

MASK = (1 << 64) - 1
GAMMA = 0x9E3779B97F4A7C15


class SplitMix64:
    """SplitMix64 (Steele, Lea and Flood 2014) with signal-core's uniform and normal draws."""

    def __init__(self, seed: int) -> None:
        self.state = seed & MASK

    def next_u64(self) -> int:
        self.state = (self.state + GAMMA) & MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        return z ^ (z >> 31)

    def random(self) -> float:
        return (self.next_u64() >> 11) * 2.0**-53  # exact: 53 bits times a power of two

    def uniform(self, low: float, high: float) -> float:
        return low + (high - low) * self.random()

    def uniforms(self, low: float, high: float, shape) -> np.ndarray:
        count = math.prod(shape) if isinstance(shape, tuple) else shape
        return np.array([self.uniform(low, high) for _ in range(count)], dtype=float).reshape(shape)

    def normal_pair(self) -> tuple[float, float]:
        """Box-Muller: u1 = 1 - random() in (0, 1], u2 = random()."""
        u1 = 1.0 - self.random()
        u2 = self.random()
        r = math.sqrt(-2.0 * math.log(u1))
        return r * math.cos(2 * math.pi * u2), r * math.sin(2 * math.pi * u2)

    def normals(self, n: int) -> np.ndarray:
        """n standard normal numbers, two per pair; an odd last one takes the first of a fresh pair."""
        out = []
        while len(out) < n:
            out.extend(self.normal_pair())
        return np.array(out[:n])


# The reference implementation: lifesound.py -------------------------------------------------------


def n_samples(dur: float, sr: int) -> int:
    return int(round(dur * sr))


def osc(freq, dur: float, sr: int, phase: float = 0.0, shape: str = "sine") -> np.ndarray:
    n = n_samples(dur, sr)
    f = np.broadcast_to(np.asarray(freq, dtype=float), (n,))
    ph = 2 * np.pi * np.cumsum(f) / sr + phase
    if shape == "sine":
        return np.sin(ph)
    if shape == "triangle":
        return 2 / np.pi * np.arcsin(np.sin(ph))
    raise ValueError(shape)


def additive(f0, dur: float, partial_amps, sr: int) -> np.ndarray:
    out = np.zeros(n_samples(dur, sr))
    for r, a in zip(range(1, len(partial_amps) + 1), partial_amps, strict=True):
        out += np.asarray(a) * osc(np.asarray(f0) * r, dur, sr)
    return out


def adsr(n: int, sr: int, a=0.01, d=0.1, s=0.7, r=0.2) -> np.ndarray:
    na, nd, nr = int(a * sr), int(d * sr), int(r * sr)
    ns = max(n - na - nd - nr, 0)
    env = np.concatenate(
        [
            np.linspace(0, 1, na, endpoint=False),
            np.linspace(1, s, nd, endpoint=False),
            np.full(ns, s),
            np.linspace(s, 0, nr),
        ]
    )
    return np.pad(env, (0, max(n - len(env), 0)))[:n]


def exp_decay(n: int, t60: float, sr: int) -> np.ndarray:
    return np.exp(-math.log(1000) * np.arange(n) / (sr * t60))  # lifesound.py: 6.907755


def fade(x: np.ndarray, fade_in: float, fade_out: float, sr: int) -> np.ndarray:
    y = x.copy()
    ni, no = int(fade_in * sr), int(fade_out * sr)
    if ni:
        y[:ni] *= np.linspace(0, 1, ni)[:, None]
    if no:
        y[-no:] *= np.linspace(1, 0, no)[:, None]
    return y


BAR_MODES = (1.0, 2.756, 5.404, 8.933)


def modal_chime(freq: float, dur: float, brightness: float, sr: int) -> np.ndarray:
    n = n_samples(dur, sr)
    t = np.arange(n) / sr
    out = np.zeros(n)
    for k, ratio in enumerate(BAR_MODES):
        amp = (0.55**k) * (brightness**k)
        t60 = dur / (1 + 1.6 * k)  # higher modes die away faster
        out += amp * np.sin(2 * np.pi * freq * ratio * t) * exp_decay(n, t60, sr)
    strike = np.exp(-t / 0.002) * 0.15  # tiny noise-free "strike" transient
    out[: len(strike)] += strike * np.sin(2 * np.pi * freq * 6.0 * t)
    return out / (np.max(np.abs(out)) + 1e-12)


def fm_bell(fc: float, dur: float, ratio: float, index: float, sr: int) -> np.ndarray:
    n = n_samples(dur, sr)
    t = np.arange(n) / sr
    env = exp_decay(n, dur, sr)
    idx = index * env  # brightness decays with loudness, like a real bell
    y = env * np.sin(2 * np.pi * fc * t + idx * np.sin(2 * np.pi * fc * ratio * t))
    return y * adsr(n, sr, a=0.002, d=0.0, s=1.0, r=0.05)


def soft_voice(freq: float, dur: float, sr: int, vibrato_hz: float, vibrato_cents: float) -> np.ndarray:
    t = np.arange(n_samples(dur, sr)) / sr
    f = freq * 2 ** (vibrato_cents / 1200 * np.sin(2 * np.pi * vibrato_hz * t) * np.minimum(t / 0.4, 1))
    y = additive(f, dur, [1.0, 0.25, 0.08, 0.03], sr)
    return y * adsr(len(y), sr, a=0.08, d=0.2, s=0.8, r=min(0.4, dur / 3))


def heartbeat(bpm: float, dur: float, sr: int, f0: float) -> np.ndarray:
    out = np.zeros(n_samples(dur, sr))
    thump_n = n_samples(0.18, sr)
    tt = np.arange(thump_n) / sr
    thump = np.sin(2 * np.pi * f0 * tt * (1 - 0.35 * tt / 0.18)) * np.exp(-tt / 0.045)
    beat = 60.0 / bpm
    s2_delay = min(0.30, beat * 0.4)
    t = 0.0
    while t < dur:
        for offset, amp in ((0.0, 1.0), (s2_delay, 0.6)):
            i = n_samples(t + offset, sr)
            if i + thump_n < len(out):
                out[i : i + thump_n] += amp * thump
        t += beat
    return out


def pink_noise(dur: float, sr: int, seed: int, rows: int = 16) -> np.ndarray:
    rng = SplitMix64(seed)
    n = n_samples(dur, sr)
    out = rng.uniforms(-1, 1, n)
    for k in range(1, rows):
        hold = 2**k
        vals = rng.uniforms(-1, 1, n // hold + 2)
        out += np.repeat(vals, hold)[:n]
    out -= out.mean()
    return out / (np.max(np.abs(out)) + 1e-12)


def box_lowpass(x: np.ndarray, cutoff_hz: float, sr: int, passes: int = 3) -> np.ndarray:
    h = max(int(0.44 * sr / cutoff_hz) // 2, 1)
    L = 2 * h + 1
    y = x.astype(float)
    for _ in range(passes):
        padded = np.pad(y, [(h + 1, h)] + [(0, 0)] * (y.ndim - 1), mode="edge")
        c = np.cumsum(padded, axis=0)
        y = (c[L:] - c[:-L]) / L
    return y


def reverb(x: np.ndarray, t60: float, mix: float, sr: int, seed: int) -> np.ndarray:
    """lifesound.reverb's recipe; the convolution is done directly, sample by sample."""
    rng = SplitMix64(seed)
    n_ir = n_samples(t60, sr)
    env = exp_decay(n_ir, t60, sr)
    ir = np.stack([box_lowpass(rng.normals(n_ir), 6000, sr, 1) * env for _ in range(2)], axis=1)
    ir /= np.sqrt(np.sum(ir**2, axis=0, keepdims=True))
    wet = np.stack([np.convolve(x[:, c], ir[:, c]) for c in range(2)], axis=1)
    dry = np.vstack([x, np.zeros((n_ir - 1, 2))])
    return (1 - mix) * dry + mix * wet


def pan(x: np.ndarray, position: float) -> np.ndarray:
    a = (position + 1) * np.pi / 4
    return np.stack([x * np.cos(a), x * np.sin(a)], axis=1)


def mix_into(buf: np.ndarray, sig: np.ndarray, start: int, gain: float) -> None:
    """lifesound.mix_into, from the frame `start`; whatever runs past the end of `buf` is dropped."""
    if start >= len(buf):
        return
    m = min(len(sig), len(buf) - start)
    buf[start : start + m] += gain * sig[:m]


def normalize(x: np.ndarray, target_rms_dbfs: float, peak_ceiling_dbfs: float, sr: int) -> np.ndarray:
    x = x - box_lowpass(x, 12.0, sr)  # the zero-phase 12 Hz high-pass
    rms_dbfs = 20 * np.log10(np.sqrt(np.mean(np.square(x))))  # lifesound.py added 1e-12 to the RMS
    y = x * 10 ** ((target_rms_dbfs - rms_dbfs) / 20)
    peak = np.max(np.abs(y))
    ceiling = 10 ** (peak_ceiling_dbfs / 20)
    if peak > ceiling:
        y *= ceiling / peak
    return y


def wav_bytes(x: np.ndarray, sr: int, seed: int) -> bytes:
    """lifesound.write_wav, into memory."""
    rng = SplitMix64(seed)
    dither = (rng.uniforms(-0.5, 0.5, x.shape) + rng.uniforms(-0.5, 0.5, x.shape)) / 32768
    pcm = np.clip(np.round((x + dither) * 32767), -32768, 32767).astype("<i2")
    out = io.BytesIO()
    with wave.open(out, "wb") as w:
        w.setnchannels(x.shape[1])
        w.setsampwidth(2)
        w.setframerate(sr)
        w.writeframes(pcm.tobytes())
    return out.getvalue()


NOTE_NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]


def midi_to_hz(m: float) -> float:
    return 440.0 * 2 ** ((m - 69) / 12)


def hz_to_note(f: float) -> str:
    m = 69 + 12 * np.log2(f / 440.0)
    mi = int(round(m))
    cents = int(round((m - mi) * 100))
    return f"{NOTE_NAMES[mi % 12]}{mi // 12 - 1} {cents:+d}c"


# The reference implementation: egg_models.py ---------------------------------------------------

HUMAN = {
    "duration_h": 6.0,
    "first_transient_s": 240.0,
    "spike_rise_s": 15.0,
    "spike_decay_s": 60.0,
    "interval_start_min": 12.0,
    "interval_end_min": 25.0,
    "spike_amplitude": 0.75,
    "jitter": 0.08,
    "n_zinc_sparks": 1,
    "zinc_first_fraction": 0.15,
    "zinc_follow_decay": 0.45,
    "zinc_delay_s": 60.0,
    "camkii_on_s": 8.0,
    "camkii_off_s": 75.0,
    "camkii_hill_k": 0.35,
    "camkii_hill_n": 4.0,
    "event_thresholds": [
        ["Cortical granule exocytosis / zona block", 0.10],
        ["Resumption of meiosis (anaphase II)", 0.25],
        ["Second polar body extruded", 0.45],
        ["Recruitment of maternal mRNAs", 0.70],
        ["Pronuclei form; oscillations cease", 1.00],
    ],
    "seed": 11,
}
MOUSE = HUMAN | {
    "duration_h": 4.0,
    "first_transient_s": 140.0,
    "spike_rise_s": 5.0,
    "spike_decay_s": 25.0,
    "interval_start_min": 10.0,
    "interval_end_min": 15.0,
    "n_zinc_sparks": 3,
    "zinc_first_fraction": 0.10,
}
PRESETS = {"human": HUMAN, "mouse": MOUSE}
SPERM = {"beat_hz_mean": 14.5, "beat_hz_spread": 3.0, "n_sperm": 12, "seed": 5}


def spike_times(p: dict) -> np.ndarray:
    rng = SplitMix64(p["seed"])
    t_end = p["duration_h"] * 3600
    times = [0.0]
    t = p["first_transient_s"] + p["interval_start_min"] * 60 * 0.6
    while t < t_end - 120:
        times.append(t)
        frac = t / t_end
        interval = 60 * (p["interval_start_min"] + frac * (p["interval_end_min"] - p["interval_start_min"]))
        t += interval * (1 + rng.uniform(-p["jitter"], p["jitter"]))
    return np.array(times)


def calcium_trace(p: dict, dt: float = 1.0):
    t = np.arange(0, p["duration_h"] * 3600, dt)
    ca = np.zeros_like(t)
    onsets = spike_times(p)
    r, d = p["spike_rise_s"], p["spike_decay_s"]
    for i, t0 in enumerate(onsets):
        s = t - t0
        on = s >= 0
        rise = 1 - np.exp(-np.clip(s, 0, None) / r)
        if i == 0:  # long first transient: rise, plateau, decay
            first = p["first_transient_s"]
            shape = rise * np.where(s < first, 1.0, np.exp(-np.clip(s - first, 0, None) / d))
            amp = 1.0
        else:
            shape = rise * np.exp(-np.clip(s, 0, None) / d)
            s_pk = r * np.log(1 + d / r)  # normalise so the spike peaks at `amp`
            shape /= (1 - np.exp(-s_pk / r)) * np.exp(-s_pk / d)
            amp = p["spike_amplitude"]
        ca = np.maximum(ca, amp * shape * on)
    return t, ca, onsets


def zinc_sparks(p: dict, onsets: np.ndarray):
    events, size = [], p["zinc_first_fraction"]
    for t0 in onsets[: p["n_zinc_sparks"]]:
        events.append((float(t0) + p["zinc_delay_s"], size))
        size *= p["zinc_follow_decay"]
    return events


def camkii_decoder(t: np.ndarray, ca: np.ndarray, p: dict):
    dt = t[1] - t[0]
    n, k = p["camkii_hill_n"], p["camkii_hill_k"]
    h = ca**n / (k**n + ca**n)
    A = np.zeros_like(ca)
    for i in range(1, len(t)):
        a = A[i - 1]
        A[i] = a + dt * ((1 - a) * h[i] / p["camkii_on_s"] - a / p["camkii_off_s"])
    P = np.cumsum(A) * dt
    return A, P / (P[-1] + 1e-12)


def activation_events(t: np.ndarray, progress: np.ndarray, p: dict):
    out = []
    for name, thr in p["event_thresholds"]:
        idx = np.searchsorted(progress, min(thr, 0.999))
        out.append((name, float(t[min(idx, len(t) - 1)])))
    return out


# Measured values: biological-rhythms-dataset v0.1.1 (claim id: value, DOI) ----------------------

GALLAGHER, OOI = "10.1093/humrep/dez056", "10.1098/rsos.140230"
LORENZO, OUYANG = "10.5935/1518-0557.20260005", "10.1186/s12884-020-03186-2"
MEASURED = {
    "bio:HUMAN-SPERM-BEAT-VISCOUS": (10.0, GALLAGHER),  # Hz, median
    "bio:HUMAN-SPERM-BEAT-DILUTED-SEMEN": (19.0, GALLAGHER),  # Hz, median
    "bio:HUMAN-SPERM-BEAT-HYPERACTIVATED": (11.7, OOI),  # Hz, median
    "bio:HUMAN-OVIDUCT-CILIA-BEAT": (5.3, "10.1093/humrep/17.3.584"),  # Hz, mean
    "bio:MOUSE-OVIDUCT-CILIA-BEAT": (23.3, "10.1186/1477-7827-8-48"),  # Hz, mean
    "bio:HUMAN-EMBRYO-T2": (27.48, LORENZO),  # hours after insemination, means
    "bio:HUMAN-EMBRYO-T3": (37.78, LORENZO),
    "bio:HUMAN-EMBRYO-T4": (40.4, LORENZO),
    "bio:HUMAN-EMBRYO-T5": (51.04, LORENZO),
    "bio:HUMAN-EMBRYO-T6": (54.25, LORENZO),
    "bio:HUMAN-EMBRYO-T7": (57.57, LORENZO),
    "bio:HUMAN-EMBRYO-T8": (61.51, LORENZO),
    "bio:HUMAN-EMBRYO-TM": (87.75, LORENZO),
    "bio:HUMAN-EMBRYO-TSB": (99.18, LORENZO),
    "bio:HUMAN-EMBRYO-TEB": (110.82, LORENZO),
    "bio:HUMAN-EHR-6W": (117.0, OUYANG),  # bpm, medians by gestational week
    "bio:HUMAN-EHR-7W": (146.0, OUYANG),
    "bio:HUMAN-EHR-8W": (174.0, OUYANG),
    "bio:HUMAN-EHR-9W": (176.0, OUYANG),
    "bio:HUMAN-EHR-10W": (174.0, OUYANG),
}
# heart_rate_at places the median of week w at w + 0.5 (bio:HEART-RATE-WEEK-PLACEMENT).
HEART_RATE = [(w + 0.5, MEASURED[f"bio:HUMAN-EHR-{w}W"][0]) for w in range(6, 11)]


def heart_rate_at(weeks: float) -> float:
    """The dataset's interpolation: exact at a median's week, linear in between."""
    for (w0, b0), (w1, b1) in zip(HEART_RATE, HEART_RATE[1:], strict=False):
        if w0 <= weeks <= w1:
            return b0 if weeks == w0 else b1 if weeks == w1 else b0 + (weeks - w0) * (b1 - b0) / (w1 - w0)
    raise ValueError(weeks)


# sonification-core's mapping grammar, events, render and manifest, written from its documentation --


def map_value(pm: dict, x: float) -> float:
    if pm["kind"] == "constant":
        return pm["value"]
    assert pm["kind"] == "linear"
    t = (x - pm["x_lo"]) / (pm["x_hi"] - pm["x_lo"])
    if pm["clamp"]:
        t = min(max(t, 0.0), 1.0)
    return pm["out_hi"] if t == 1.0 else pm["out_lo"] + t * (pm["out_hi"] - pm["out_lo"])


def quantise(scale: dict, midi: float) -> int:
    """The nearest note whose pitch class above the root is in the scale; halves go up."""
    member = [
        n
        for n in range(math.floor(midi) - 12, math.ceil(midi) + 13)
        if (n - scale["root"]) % 12 in scale["pitch_classes"]
    ]
    return min(member, key=lambda n: (abs(n - midi), -n))


def map_pitch(pm: dict, x: float) -> float:
    v = map_value(pm["map"], x)
    if pm["kind"] == "hz":
        return v
    assert pm["kind"] == "midi"
    return midi_to_hz(float(quantise(pm["scale"], v)) if pm["scale"] else v)


def sonify(mapping: dict, times: list, values: list, claim: str | None) -> list[dict]:
    events = []
    for t, v in zip(times, values, strict=True):
        e = {"real_s": t, "value": v}
        if claim is not None:
            e["claim"] = claim
        e |= {
            "audio_s": mapping["time"]["offset_s"] + t / mapping["time"]["speedup"],
            "hz": map_pitch(mapping["pitch"], v),
            "gain_db": map_value(mapping["gain_db"], v),
            "pan": map_value(mapping["pan"], v),
            "dur_s": map_value(mapping["duration_s"], v),
            "instrument": mapping["instrument"],
        }
        events.append(e)
    return events


def note(e: dict, sr: int) -> np.ndarray:
    i = e["instrument"]
    if i["kind"] == "modal_chime":
        return modal_chime(e["hz"], e["dur_s"], i["brightness"], sr)
    if i["kind"] == "fm_bell":
        return fm_bell(e["hz"], e["dur_s"], i["ratio"], i["index"], sr)
    if i["kind"] == "soft_voice":
        return soft_voice(e["hz"], e["dur_s"], sr, i["vibrato_hz"], i["vibrato_cents"])
    assert i["kind"] == "heartbeat"
    return heartbeat(i["bpm"], e["dur_s"], sr, e["hz"])


def panned(e: dict, sr: int) -> np.ndarray:
    return pan(note(e, sr), e["pan"])


def gain(e: dict) -> float:
    return 10 ** (e["gain_db"] / 20)


def render_events(events: list[dict], sr: int) -> np.ndarray:
    """Every note added at the frame n_samples(audio_s); the buffer ends where the last note ends."""
    frames = max(n_samples(e["audio_s"], sr) + n_samples(e["dur_s"], sr) for e in events)
    buf = np.zeros((frames, 2))
    for e in events:
        mix_into(buf, panned(e, sr), n_samples(e["audio_s"], sr), gain(e))
    return buf


def write_manifest(info: dict, series: list[dict], sr: int, seed: int) -> dict:
    layers = []
    for s in series:
        layer = {"name": s["name"]}
        if "claim" in s:
            layer["claim"] = s["claim"]
        layer |= {"mapping": s["mapping"], "events": sonify(s["mapping"], s["times"], s["values"], s.get("claim"))}
        layers.append(layer)
    events = [e for layer in layers for e in layer["events"]]
    instruments = []
    for e in events:
        if e["instrument"] not in instruments:
            instruments.append(e["instrument"])
    stem = render_events(events, sr)
    return {
        "schema": "sonification-manifest/0.1-draft",
        "title": info["title"],
        "creator": info["creator"],
        "licence": info["licence"],
        "software": {"name": "sonification-core", "version": SONIFICATION_CORE},
        "sources": info["sources"],
        "layers": layers,
        "render": {"sample_rate": sr, "seed": seed, "instruments": instruments},
        "audio": {
            "encoding": "wav-pcm16",
            "channels": 2,
            "frames": len(stem),
            "peak": float(np.max(np.abs(stem))),
            "sha256": hashlib.sha256(wav_bytes(stem, sr, seed)).hexdigest(),
        },
    }


# The piece ---------------------------------------------------------------------------------------

DEFAULTS = {
    "species": "human",
    "approach_seconds": 34.0,
    "activation_seconds": 120.0,
    "cleavage_seconds": 75.0,
    "heart_seconds": 70.0,
    "seed": 0,
    "sample_rate": 44100,
}
NAMES = ["I Approach", "II Activation", "III Cleavage", "IV Heart"]
FADES = [0.0, 8.0, 6.0, 10.0]
GAP_S = 1.5


def const(value: float) -> dict:
    return {"kind": "constant", "value": value}


def clamped(x_lo: float, x_hi: float, out_lo: float, out_hi: float) -> dict:
    return {"kind": "linear", "x_lo": x_lo, "x_hi": x_hi, "out_lo": out_lo, "out_hi": out_hi, "clamp": True}


def midi(m: float) -> dict:
    return {"kind": "midi", "map": const(m), "scale": None}


def db(amp: float) -> dict:
    return const(20 * math.log10(amp))


def clip01(x):
    return np.clip(x, 0, 1)


def factor(x: float) -> str:
    """A time-compression factor for the score: whole from 10 up, two digits below (8.3, 0.42, 0.042)."""
    decimals = sum(x < limit for limit in (10.0, 1.0, 0.1, 0.01))
    return f"{x:.{decimals}f}"


class Genesis:
    """The piece for one set of options: its description and, if `audio`, its sound."""

    def __init__(self, options: dict, audio: bool) -> None:
        self.o = o = DEFAULTS | options
        self.sr, self.seed, self.audio = o["sample_rate"], o["seed"], audio
        durations = [o[k] for k in ("approach_seconds", "activation_seconds", "cleavage_seconds", "heart_seconds")]
        self.gap = n_samples(GAP_S, self.sr)
        self.movements, self.first = [], []
        frame = 0  # every movement starts on a whole frame
        for name, d, fade_out in zip(NAMES, durations, FADES, strict=True):
            self.movements.append({"name": name, "start_s": frame / self.sr, "duration_s": d, "fade_out_s": fade_out})
            self.first.append(frame)
            frame += n_samples(d, self.sr) + self.gap
        self.out = [np.zeros((n_samples(d, self.sr), 2)) for d in durations] if audio else None
        self.sources, self.series, self.layers, self.score = [], [], [], []
        self.approach()
        self.activation()
        self.cleavage()
        self.heart()

    # Bookkeeping: sources, score rows, continuous layers and notes.

    def cite(self, claim: str, values=(), doi: str | None = None) -> None:
        if all(s["claim"] != claim for s in self.sources):
            source = {"claim": claim}
            if doi:
                source["doi"] = doi
            self.sources.append(source | {"values": [float(v) for v in values]})

    def measured(self, claim: str) -> float:
        value, doi = MEASURED[claim]
        self.cite(claim, [value], doi)
        return value

    def row(self, m: int, event: str, real: str, at: float, mapping: str, claims=()) -> None:
        for c in claims:
            self.cite(c)
        start = self.movements[m]["start_s"]
        self.score.append(
            {
                "movement": NAMES[m],
                "event": event,
                "real": real,
                "audio_s": start + at,
                "mapping": mapping,
                "claims": list(claims),
            }
        )

    def layer(self, m: int, name: str, claims, gain_: float, pan_: float, sound: dict, signal, pans=None) -> None:
        """A continuous layer: its description, and its sound added to the movement's buffer."""
        for c in claims:
            self.cite(c)
        self.layers.append(
            {"name": name, "movement": m, "claims": list(claims), "gain": gain_, "pan": pan_, "sound": sound}
        )
        if self.audio:
            x = signal()
            for position in pans or [pan_]:
                self.out[m] += gain_ * pan(x, position)

    def notes(self, m: int, name: str, mapping: dict, points: list, claim: str | None) -> None:
        """A layer of notes: its data series, and each note mixed into the movement's buffer."""
        if not points:
            return
        series = {"name": name, "mapping": mapping, "times": [p[0] for p in points], "values": [p[1] for p in points]}
        if claim:
            self.cite(claim)
            series["claim"] = claim
        self.series.append(series)
        if self.audio:
            for e in sonify(mapping, series["times"], series["values"], claim):
                mix_into(self.out[m], panned(e, self.sr), n_samples(e["audio_s"], self.sr) - self.first[m], gain(e))

    def clock(self, m: int):
        d = self.movements[m]["duration_s"]
        return self.movements[m]["start_s"], d, np.arange(n_samples(d, self.sr)) / self.sr

    # The movements.

    def approach(self) -> None:
        """I. A chorus of sperm: carrier = beat x 16 (four octaves up), loudness fluttering at the beat rate."""
        M, sr = 0, self.sr
        _, dur, t = self.clock(M)
        slowest = self.measured("bio:HUMAN-SPERM-BEAT-VISCOUS")
        fastest = self.measured("bio:HUMAN-SPERM-BEAT-DILUTED-SEMEN")
        hyperactivated = self.measured("bio:HUMAN-SPERM-BEAT-HYPERACTIVATED")
        mean, spread, n = SPERM["beat_hz_mean"], SPERM["beat_hz_spread"], SPERM["n_sperm"]
        self.cite("egg:SPERM-BEAT", [mean, spread, n])
        rng = SplitMix64(self.seed + SPERM["seed"])
        beats = np.clip(mean + spread * rng.normals(2 * math.ceil(n / 2))[:n], slowest, fastest)
        winner = int(np.argmin(np.abs(beats - mean)))
        for i, fb in enumerate(beats):
            fb = float(fb)
            enter = rng.uniform(0, dur * 0.35)
            leave = rng.uniform(dur * 0.45, dur * 0.85)
            position = rng.uniform(-0.8, 0.8)
            wins = i == winner
            claims = [
                "bio:HUMAN-SPERM-BEAT-VISCOUS",
                "bio:HUMAN-SPERM-BEAT-DILUTED-SEMEN",
                "egg:SPERM-BEAT",
                "genesis:SPERM-VOICES",
            ]
            sound = {
                "kind": "flutter",
                "beat_hz": fb,
                "octaves": 4,
                "depth": 0.45,
                "enter_s": enter,
                "leave_s": dur if wins else leave,
                "ramp_s": 3.0,
            }
            if wins:  # final approach: the slower, hyperactivated beat, to the end
                sound["switch"] = {"at_s": 0.7 * dur, "beat_hz": hyperactivated}
                claims.append("bio:HUMAN-SPERM-BEAT-HYPERACTIVATED")

            def voice(fb=fb, enter=enter, leave=dur if wins else leave, wins=wins):
                f_beat = np.where(t > dur * 0.7, hyperactivated, fb) if wins else np.full(len(t), fb)
                carrier = osc(f_beat * 16, dur, sr, shape="triangle")
                am = (1 - 0.45) + 0.45 * osc(f_beat, dur, sr)
                return carrier * am * clip01((t - enter) / 3) * clip01((leave - t) / 3)

            self.layer(
                M, f"sperm {i + 1}", claims, 0.12 * 1.6 if wins else 0.12, 0.0 if wins else position, sound, voice
            )
            self.row(
                M,
                f"sperm {i + 1} flagellar beat",
                f"{fb:.1f} Hz (drawn)",
                enter,
                f"flutter {fb:.1f} Hz; pitch {fb * 16:.0f} Hz ({hz_to_note(fb * 16)})",
                claims,
            )
        e2 = midi_to_hz(40)
        swell = {"kind": "swell", "hz": e2, "rise_s": 4.0}
        self.layer(M, "fusion swell", [], 0.25, 0.0, swell, lambda: osc(e2, dur, sr) * clip01((t - (dur - 4)) / 4))
        self.row(M, "sperm-egg fusion", "t = 0 of egg activation", dur, "swell on E2 leading into movement II")

    def activation(self) -> None:
        """II. A model of how the egg might add up its calcium spikes. Real hours are compressed into the movement."""
        M, sr, o = 1, self.sr, self.o
        start, dur, ta = self.clock(M)
        p = PRESETS[o["species"]] | {"seed": PRESETS[o["species"]]["seed"] + self.seed}
        trace = o.get("trace")
        # In the score, a time the model gives is marked; a time read from a measured trace is not.
        mark = " (model)" if trace is None else ""
        if trace is None:
            t_real, ca, onsets = calcium_trace(p)
            grid, ca_grid = t_real, ca
        else:
            t_real = np.array(trace["t"]) - trace["t"][0]
            ca = np.array(trace["values"])
            onsets = t_real[1:][(ca[1:] >= 0.5) & (ca[:-1] < 0.5)]
            grid = np.arange(math.floor(t_real[-1]) + 1.0)  # the decoder's own 1 s step
            ca_grid = np.interp(grid, t_real, ca)
        A, progress = camkii_decoder(grid, ca_grid, p)
        T_real = float(t_real[-1])
        C = T_real / dur  # real seconds per audio second
        time = {"speedup": C, "offset_s": start}

        def before_end(real: float) -> bool:
            """An hour tick or a chord voice gets a note unless it lies in the last billionth of the trace.

            In practice that is the trace's very end: the events lie on a one-second grid and the ticks
            on whole hours. Real time decides, with that margin, because nothing at the end is exact:
            the span is the last time minus the first, and real / C comes out as the movement's end,
            just below it or just above it. Before the margin a held voice has a length above 0.
            """
            return real < T_real * (1.0 - 1e-9)

        self.activation_plan = (
            {"params": p} | ({"trace": trace} if trace else {}) | {"real_span_s": T_real, "speedup": C}
        )
        self.row(
            M,
            "time compression",
            f"{T_real / 3600:.2f} h real{mark}",
            0.0,
            f"1 audio second = {factor(C)} real seconds (x{factor(C)})",
        )

        # (a) drone: the moving oviduct, its loudness fluttering at the ciliary beat rate
        cilia = "bio:HUMAN-OVIDUCT-CILIA-BEAT" if o["species"] == "human" else "bio:MOUSE-OVIDUCT-CILIA-BEAT"
        cilia_hz = self.measured(cilia)
        e1 = midi_to_hz(28)
        partials = [0.5, 0.35, 0.2, 0.12]
        drone = {
            "kind": "drone",
            "hz": e1,
            "partials": partials,
            "flutter_hz": cilia_hz,
            "flutter_depth": 0.12,
            "rise_s": 6.0,
        }
        self.layer(
            M,
            "oviduct cilia drone",
            [cilia],
            0.18,
            0.0,
            drone,
            lambda: (
                additive(e1, dur, partials, sr) * (1 - 0.12 * (0.5 + 0.5 * osc(cilia_hz, dur, sr))) * clip01(ta / 6)
            ),
        )
        self.row(
            M,
            "oviduct cilia / micro-vibration bed",
            f"{cilia_hz:.1f} Hz flutter",
            0.0,
            f"E1 {e1:.1f} Hz drone + harmonics, loudness flutter at the measured ciliary beat rate",
            [cilia],
        )

        # (b) calcium: pad loudness and brightness; partial k grows as Ca^(0.6 + 0.35 k)
        # The claim that says how the calcium and its onsets are known: the model, or the rule for a measured trace.
        calcium = ["egg:CALCIUM-TRACE-MODEL" if trace is None else "genesis:MEASURED-TRACE"]
        self.cite(calcium[0], onsets)
        chord = [midi_to_hz(m) for m in (40, 47, 52, 54, 59)]  # E2 B2 E3 F#3 B3

        def pad():
            ca_a = np.interp(ta * C, t_real, ca)  # calcium on the audio clock
            out = np.zeros(len(ta))
            for f in chord:
                out += additive(f, dur, [(0.08 + ca_a) ** (0.6 + 0.35 * k) / (k + 1) for k in range(6)], sr)
            return out

        sound = {
            "kind": "pad",
            "chord_hz": chord,
            "partials": 6,
            "floor": 0.08,
            "exponent": 0.6,
            "exponent_step": 0.35,
            "spread": 0.15,
        }
        self.layer(M, "calcium pad", calcium, 0.09, 0.0, sound, pad, pans=[-0.15, 0.15])

        # (c) every spike onset: a soft low mallet
        spikes = []
        for i, t0 in enumerate(onsets):
            ta0 = float(t0) / C
            if ta0 < dur - 1:
                spikes.append((float(t0), float(i + 1)))
                self.row(
                    M,
                    f"Ca2+ spike {i + 1}",
                    f"{t0 / 60:.1f} min{mark}",
                    ta0,
                    "pad brightens with [Ca2+]; low mallet E3 at onset",
                    calcium,
                )
        mallet = {
            "time": time,
            "pitch": midi(52.0),
            "gain_db": db(0.20),
            "pan": const(0.0),
            "duration_s": const(2.5),
            "instrument": {"kind": "modal_chime", "brightness": 0.4},
        }
        self.notes(M, "calcium spikes", mallet, spikes, calcium[0])

        # (c2) context cue: a faint high tick at every real hour before the trace's end; a measured
        # trace's time 0 is its first sample
        since = "after fusion" if trace is None else "into the trace"
        hours = []
        for h in range(1, int(T_real // 3600) + 1):
            ta_h = h * 3600 / C
            if before_end(3600.0 * h):
                hours.append((3600.0 * h, float(h)))
                self.row(
                    M,
                    f"real-time marker: {h} h",
                    f"{h} h {since}",
                    ta_h,
                    "faint high tick (context cue, one per real hour)",
                    ["genesis:HOUR-MARKERS"],
                )
        tick = {
            "time": time,
            "pitch": midi(96.0),
            "gain_db": db(0.05),
            "pan": const(0.6),
            "duration_s": const(0.3),
            "instrument": {"kind": "modal_chime", "brightness": 0.3},
        }
        self.notes(M, "hour markers", tick, hours, "genesis:HOUR-MARKERS")

        # (d) zinc sparks: bursts of chimes, their number growing with the spark's size
        if trace is None:
            sparks = zinc_sparks(p, onsets)
            self.cite("egg:ZINC-SPARK-SIZES", [size for _, size in sparks])
            self.cite("egg:ZINC-SPARK-DELAY", [p["zinc_delay_s"]])
            e_pentatonic = {"root": 4, "pitch_classes": [0, 2, 4, 7, 9]}
            bars = [88.0, 90.0, 92.0, 95.0, 97.0, 100.0, 102.0, 104.0]  # E6 pentatonic
            rng = SplitMix64(p["seed"])  # the egg model's own seed, as in the earlier piece
            for j, (tz, size) in enumerate(sparks):
                ta0 = tz / C
                n_grains = max(3, int(220 * size))
                burst = []
                for g in range(n_grains):
                    bar = bars[min(int(rng.random() * len(bars)), len(bars) - 1)]
                    burst.append((rng.uniform(0, 1.6) * (g / n_grains), bar))
                chime = {
                    "time": {"speedup": 1.0, "offset_s": start + ta0},
                    "pitch": {"kind": "midi", "map": clamped(88.0, 104.0, 88.0, 104.0), "scale": e_pentatonic},
                    "gain_db": db(0.09 * (0.6 + 3 * size)),
                    "pan": clamped(88.0, 104.0, -1.0, 1.0),
                    "duration_s": const(2.2),
                    "instrument": {"kind": "modal_chime", "brightness": 1.1},
                }
                # The burst's points (a delay, a note) are random ornament: the piece's own claim says so.
                self.notes(M, f"zinc spark {j + 1}", chime, burst, "genesis:ZINC-BURST")
                if j == 0:
                    bell = {
                        "time": time,
                        "pitch": midi(76.0),
                        "gain_db": db(0.22),
                        "pan": const(0.0),
                        "duration_s": const(7.0),
                        "instrument": {"kind": "fm_bell", "ratio": 1.4, "index": 10.0},
                    }
                    self.notes(M, "zinc spark bell", bell, [(tz, size)], "egg:ZINC-SPARK-DELAY")
                self.row(
                    M,
                    f"zinc spark {j + 1}",
                    f"{tz / 60:.1f} min; size {size:.3f} (model)",
                    ta0,
                    f"{n_grains} chime grains (E6 pentatonic); FM bell on spark 1",
                    ["egg:ZINC-SPARK-SIZES", "egg:ZINC-SPARK-DELAY", "genesis:ZINC-BURST"],
                )

        # (e) CaMKII activity: the level of a high shimmer; progress thresholds: chord voices enter
        b5, fs6 = midi_to_hz(83), midi_to_hz(90)
        shimmer = {"kind": "shimmer", "hz": [b5, fs6], "amps": [1.0, 0.4]}
        self.layer(
            M,
            "CaMKII shimmer",
            ["egg:CAMKII-MODEL"],
            0.035,
            0.3,
            shimmer,
            lambda: (osc(b5, dur, sr) + 0.4 * osc(fs6, dur, sr)) * np.interp(ta * C, grid, A),
        )
        self.cite("egg:EVENT-THRESHOLDS", [thr for _, thr in p["event_thresholds"]])
        entries = (59, 64, 68, 71, 76)  # B3 E4 G#4 B4 E5: an E major chord builds up
        for (name, t_ev), (_, thr), m in zip(
            activation_events(grid, progress, p), p["event_thresholds"], entries, strict=True
        ):
            ta0 = t_ev / C
            sounds = before_end(t_ev)  # an event at the very end of the trace has no note: the row says so
            if sounds:
                position = float(np.interp(m, (59, 76), (-0.5, 0.5)))
                voice = {
                    "time": time,
                    "pitch": midi(float(m)),
                    "gain_db": db(0.07),
                    "pan": const(position),
                    "duration_s": const(dur - ta0),
                    "instrument": {"kind": "soft_voice", "vibrato_hz": 5.0, "vibrato_cents": 8.0},
                }
                self.notes(M, name, voice, [(t_ev, thr)], "egg:EVENT-THRESHOLDS")
            pitch = hz_to_note(midi_to_hz(m))
            self.row(
                M,
                name,
                f"{t_ev / 60:.1f} min (model)",  # the decoder places it, with a measured trace too
                ta0,
                f"voice {pitch} enters (CaMKII progress threshold)"
                if sounds
                else f"no note: voice {pitch} would enter as the movement ends (CaMKII progress threshold)",
                ["egg:EVENT-THRESHOLDS", "egg:CAMKII-MODEL"],
            )

    def cleavage(self) -> None:
        """III. Cell number N: harmonics 1..N of C2 sound. The embryo climbs the harmonic series."""
        M, sr = 2, self.sr
        start, dur, ta = self.clock(M)
        f0 = midi_to_hz(36)
        timeline = "genesis:CLEAVAGE-TIMELINE"
        steps = [(0.0, 1, timeline)]
        for k in range(2, 9):
            steps.append((self.measured(f"bio:HUMAN-EMBRYO-T{k}"), k, f"bio:HUMAN-EMBRYO-T{k}"))
        t8, tM = steps[-1][0], self.measured("bio:HUMAN-EMBRYO-TM")
        for cells, frac in ((12, 0.35), (16, 0.6), (24, 0.85), (32, 1.0)):
            steps.append((t8 + frac * (tM - t8), cells, timeline))  # assumed, towards compaction
        tSB = self.measured("bio:HUMAN-EMBRYO-TSB")
        tEB = self.measured("bio:HUMAN-EMBRYO-TEB")
        T_h = tEB + 4  # four hours past the expanded blastocyst: the piece's assumption
        C_h = T_h / dur  # real hours per audio second
        time = {"speedup": 3600 * C_h, "offset_s": start}
        self.row(
            M,
            "time compression",
            f"{T_h:.2f} h real: {tEB:.2f} h + 4 h (assumed)",
            0.0,
            f"1 audio second = {C_h:.2f} real hours; harmonic k = {f0:.1f} x k Hz",
            ["bio:HUMAN-EMBRYO-TEB", timeline],
        )
        chime = {
            "time": time,
            "pitch": {
                "kind": "hz",
                "map": {"kind": "linear", "x_lo": 0.0, "x_hi": 1.0, "out_lo": 0.0, "out_hi": 2 * f0, "clamp": False},
            },
            "gain_db": db(0.12),
            "pan": const(0.0),
            "duration_s": const(2.0),
            "instrument": {"kind": "modal_chime", "brightness": 0.8},
        }
        prev = 0
        for t_h, cells, source in steps:
            at = t_h / C_h
            for j, k in enumerate(range(prev + 1, cells + 1)):
                enter = at + 0.25 * j  # asynchronous: stagger the new voices
                if k * f0 > 9000 or enter >= dur:
                    continue
                sound = {"kind": "harmonic", "hz": k * f0, "phase": float(k), "enter_s": enter, "rise_s": 0.6}
                position = ((k * 0.618) % 1) * 1.4 - 0.7
                self.layer(
                    M,
                    f"harmonic {k}",
                    [source],
                    0.06 / math.sqrt(k),
                    position,
                    sound,
                    lambda k=k, enter=enter: osc(k * f0, dur, sr, phase=k) * clip01((ta - enter) / 0.6),
                )
            if (cells <= 8 or cells in (16, 32)) and at < dur:
                self.notes(M, f"{cells}-cell stage", chime, [(3600 * t_h, float(cells))], source)
            self.row(
                M,
                f"{cells}-cell stage",
                f"{t_h:.2f} h" + (" (assumed)" if cells > 8 else ""),
                at,
                f"harmonics {prev + 1}-{cells} enter (top = {f0 * cells:.0f} Hz, {hz_to_note(f0 * cells)})",
                [source],
            )
            prev = cells
        # blastocoel cavity: a slow breath of filtered pink noise
        t_sb = tSB / C_h
        seed = self.seed + 21

        def breath():
            noise = box_lowpass(pink_noise(dur, sr, seed), 900, sr)
            x = noise * clip01((ta - t_sb) / 6) * ((1 - 0.4) + 0.4 * osc(0.1, dur, sr))
            return x / (np.max(np.abs(x)) + 1e-9)

        sound = {
            "kind": "breath",
            "cutoff_hz": 900.0,
            "noise_seed": seed,
            "enter_s": t_sb,
            "rise_s": 6.0,
            "swell_hz": 0.1,
            "swell_depth": 0.4,
        }
        self.layer(M, "blastocoel breath", ["bio:HUMAN-EMBRYO-TSB"], 0.5 * 0.12, 0.0, sound, breath)
        self.row(
            M,
            "blastocoel cavity forms",
            f"{tSB:.2f} h",
            t_sb,
            "filtered-noise 'breath' at 0.1 Hz",
            ["bio:HUMAN-EMBRYO-TSB"],
        )

    def heart(self) -> None:
        """IV. The embryonic heart rate at its real tempo, while the gestational weeks are compressed."""
        M, sr = 3, self.sr
        start, dur, ta = self.clock(M)
        seed = self.seed + 33

        def whoosh():
            w = box_lowpass(pink_noise(dur, sr, seed), 350, sr)
            return w / (np.max(np.abs(w)) + 1e-9) * clip01(ta / 5)

        self.layer(
            M,
            "low noise bed",
            [],
            0.10,
            0.0,
            {"kind": "whoosh", "cutoff_hz": 350.0, "noise_seed": seed, "rise_s": 5.0},
            whoosh,
        )
        mother = ["genesis:MATERNAL-HEARTBEAT"]
        self.layer(
            M,
            "maternal heartbeat",
            mother,
            0.55,
            -0.25,
            {"kind": "heartbeat", "bpm": 72.0, "hz": 38.0},
            lambda: heartbeat(72.0, dur, sr, 38.0),
        )
        self.row(
            M,
            "mother's heartbeat",
            "72 bpm (assumed)",
            0.0,
            "steady tempo, left; an artistic assumption, not a measured value",
            mother,
        )
        for name, m, g in (("C3", 48, 0.05), ("G3", 55, 0.04), ("E4", 64, 0.035)):
            hz = midi_to_hz(m)
            self.layer(
                M,
                f"closing chord {name}",
                [],
                g,
                0.0,
                {"kind": "voice", "hz": hz, "vibrato_hz": 5.0, "vibrato_cents": 6.0},
                lambda hz=hz: soft_voice(hz, dur, sr, 5.0, 6.0),
            )
        for w in range(6, 11):
            self.measured(f"bio:HUMAN-EHR-{w}W")
        ga_start, ga_end = HEART_RATE[0][0], HEART_RATE[-1][0]
        self.cite("bio:HEART-RATE-AT", [ga_start, ga_end])

        def weeks(t: float) -> float:
            return ga_start + (ga_end - ga_start) * t / dur

        beats, t = [], 2.0
        while t < dur - 1:
            ga = weeks(t)
            bpm = heart_rate_at(ga)
            if len(beats) % 40 == 0:
                self.row(
                    M,
                    f"embryo heart {ga:.1f} weeks GA",
                    f"{bpm:.0f} bpm (interpolated)",  # the dataset's value between two weekly medians
                    t,
                    "real tempo, right; gestational time compressed",
                    ["bio:HEART-RATE-AT", "genesis:HEART-AGE-SWEEP"],
                )
            beats.append((t, ga))
            t += 60.0 / bpm
        beat = {
            "time": {"speedup": 1.0, "offset_s": start},
            "pitch": {"kind": "hz", "map": const(70.0)},
            "gain_db": clamped(weeks(2.0), weeks(6.0), 20 * math.log10(0.45 * 2.0 / 6.0), 20 * math.log10(0.45)),
            "pan": const(0.25),
            "duration_s": const(0.5),
            "instrument": {"kind": "heartbeat", "bpm": 60.0},
        }
        # A beat's point is (its time in the movement, its age by the sweep): the piece's own claim says so.
        self.notes(M, "embryo heartbeat", beat, beats, "genesis:HEART-AGE-SWEEP")

    # The piece as data, and as sound.

    def piece(self) -> dict:
        o = self.o
        variant = (
            " (measured calcium trace)"
            if "trace" in o
            else " (mouse egg activation)"
            if o["species"] == "mouse"
            else ""
        )
        return {
            "options": o,
            "info": {
                "title": "Genesis" + variant,
                "creator": "Chethan Dandebala Venkatarama",
                "licence": "CC-BY-4.0",
                "sources": self.sources,
            },
            "series": self.series,
            "plan": {
                "sample_rate": self.sr,
                "seed": self.seed,
                "movements": self.movements,
                "activation": self.activation_plan,
                "layers": self.layers,
                "master": {
                    "gap_s": GAP_S,
                    "reverb_t60_s": 3.0,
                    "reverb_mix": 0.22,
                    "reverb_seed": self.seed + 7,
                    "fade_in_s": 1.0,
                    "fade_out_s": 4.0,
                    "target_rms_dbfs": -18.0,
                    "peak_ceiling_dbfs": -1.0,
                    "dither_seed": self.seed + 3,
                },
            },
            "score": self.score,
        }

    def mix(self) -> np.ndarray:
        """Each movement times its closing fade, a gap after each, then reverb, a fade and normalisation."""
        parts = []
        for m, part in zip(self.movements, self.out, strict=True):
            if m["fade_out_s"]:
                t = np.arange(len(part)) / self.sr
                part = part * clip01((m["duration_s"] - t) / m["fade_out_s"])[:, None]
            parts += [part, np.zeros((self.gap, 2))]
        piece = reverb(np.vstack(parts), 3.0, 0.22, self.sr, self.seed + 7)
        return normalize(fade(piece, 1.0, 4.0, self.sr), -18.0, -1.0, self.sr)


def compose(options: dict) -> dict:
    return Genesis(options, audio=False).piece()


def render(options: dict) -> tuple[dict, dict]:
    """The piece and what `render` must return for it: the manifest and the full mix's audio record."""
    g = Genesis(options, audio=True)
    piece = g.piece()
    full = g.mix()
    audio = {
        "encoding": "wav-pcm16",
        "channels": 2,
        "frames": len(full),
        "peak_dbfs": float(20 * np.log10(np.max(np.abs(full)))),
        "rms_dbfs": float(20 * np.log10(np.sqrt(np.mean(np.square(full))))),
        "sha256": hashlib.sha256(wav_bytes(full, g.sr, g.seed + 3)).hexdigest(),
    }
    return piece, {"manifest": write_manifest(piece["info"], piece["series"], g.sr, g.seed), "audio": audio}


def score_csv(rows: list[dict]) -> str:
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(["movement", "biological event", "real value / time", "audio time (s)", "mapping"])
    for r in rows:
        w.writerow([r["movement"], r["event"], r["real"], f"{r['audio_s']:.2f}", r["mapping"]])
    return out.getvalue()


# Golden-vector cases -----------------------------------------------------------------------------


def case(claim: str, fn: str, args: list, expected, note_: str) -> dict:
    return {"claim": claim, "fn": fn, "args": args, "expected": expected, "note": note_}


def error(fn: str, args: list, note_: str) -> dict:
    return {"claim": "genesis:INPUT-VALIDATION", "fn": fn, "args": args, "error": True, "note": note_}


SHORT = {"approach_seconds": 6.0, "activation_seconds": 6.0, "cleavage_seconds": 6.0, "heart_seconds": 6.0}
# A measured-style trace: two pulses of calcium and the start of a third over 70 minutes, sampled every 20 s
# from t = 100 s. It is longer than an hour, so that one hour tick is reached.
TRACE_T = [100.0 + 20.0 * i for i in range(211)]
TRACE = {
    "t": TRACE_T,
    "values": [round(0.05 + 0.9 * max(0.0, math.sin((t - 100.0) / 3000.0 * 3 * math.pi)) ** 2, 6) for t in TRACE_T],
}
# A constant recording of exactly one hour whose first time is not 0: its span, 4096.02 - 496.02, comes out as
# 3600.0000000000005 s. The one full hour and all five activation events fall on its end and have no note.
END_TRACE = {"t": [496.02, 2296.02, 4096.02], "values": [0.0, 0.0, 0.0]}


def compositions() -> list[dict]:
    claim = "genesis:COMPOSE-MATCHES-REFERENCE"
    options = [
        ({}, "the released piece: human, seed 0, 44.1 kHz"),
        ({"species": "mouse", "seed": 7}, "the mouse egg: three zinc sparks, the mouse ciliary beat"),
        (
            {"trace": TRACE, "activation_seconds": 30.0, "sample_rate": 8000},
            "a measured calcium trace: no zinc sparks, one hour tick 'into the trace'",
        ),
        (
            SHORT | {"approach_seconds": 7.3333, "cleavage_seconds": 20.5, "sample_rate": 22050, "seed": 4294967295},
            "the largest seed; movement starts rounded to whole frames",
        ),
        (
            SHORT | {"trace": END_TRACE, "activation_seconds": 99.0, "sample_rate": 8000},
            "a recording that ends on a full hour and on its five events: no tick and no voice at the trace's end",
        ),
    ]
    return [case(claim, "compose", [o], compose(o), n) for o, n in options]


def renders() -> tuple[list[dict], list[dict]]:
    """Short pieces: the full mix as samples (one piece) and as hashes (four)."""
    human, mouse = SHORT | {"sample_rate": 300, "seed": 3}, SHORT | {"species": "mouse", "sample_rate": 1000, "seed": 9}
    traced = SHORT | {"trace": TRACE, "activation_seconds": 30.0, "sample_rate": 300, "seed": 5}
    # At 300 Hz and 1 kHz the box filter of both noises has its shortest length, 3 samples, at any cutoff
    # above 110 Hz, and the three slowest rows of the pink noise hold one value for a whole 6 s movement.
    # At 11,025 Hz the filters are 5 and 13 samples long (900 and 350 Hz) and every row changes. The
    # hashes of that piece pin those two lengths, not the cutoffs: 0.44 * 11025 = 4851, so every cutoff
    # above 808.5 and up to 1212.75 Hz gives 5 samples and every cutoff above 346.5 and up to 404.25 Hz
    # gives 13. The cutoffs themselves are render settings, which the compose cases compare.
    wider = SHORT | {"sample_rate": 11025, "seed": 4}
    g = Genesis(human, audio=True)
    samples = [round(float(v), 10) for v in g.mix().reshape(-1)]
    mixes = [
        case(
            "genesis:MIX-MATCHES-REFERENCE",
            "mix",
            [g.piece()],
            samples,
            "33 s at 300 Hz, human, seed 3; samples rounded to 10 decimals",
        )
    ]
    hashes = []
    for o, n in (
        (human, "33 s at 300 Hz, human, seed 3"),
        (mouse, "33 s at 1 kHz, mouse, seed 9"),
        (traced, "57 s at 300 Hz, a measured calcium trace, seed 5: the pad and the shimmer follow the trace"),
        (wider, "33 s at 11,025 Hz, human, seed 4: noise filters of 5 and 13 samples, and every row of the pink noise"),
    ):
        piece, expected = render(o)
        hashes.append(case("genesis:RENDER-MATCHES-REFERENCE", "render", [piece], expected, n))
    return mixes, hashes


def scores() -> list[dict]:
    rows = compose(SHORT | {"sample_rate": 300})["score"]
    odd = [
        {
            "movement": "I",
            "event": 'a "quoted", event',
            "real": "1,5 Hz",
            "audio_s": 2.675,
            "mapping": "line\nbreak",
            "claims": [],
        }
    ]
    return [
        case(
            "genesis:SCORE-CSV",
            "score_csv",
            [rows],
            score_csv(rows),
            "the score of a short piece, against Python's csv.writer",
        ),
        case("genesis:SCORE-CSV", "score_csv", [odd], score_csv(odd), "commas, quotes and a line break are quoted"),
        case("genesis:SCORE-CSV", "score_csv", [[]], score_csv([]), "no rows: the header alone"),
    ]


def errors() -> list[dict]:
    """The crate's own input rules (not oracle output): each case must be rejected."""
    out = [
        error("compose", [{"approach_seconds": 5.9}], "a movement shorter than 6 s"),
        error("compose", [{"activation_seconds": 601.0}], "a movement longer than 600 s"),
        error("compose", [{"cleavage_seconds": -75.0}], "a negative length"),
        error("compose", [{"heart_seconds": "70"}], "a length that is not a number"),
        error("compose", [{"sample_rate": 199}], "a sample rate below 200"),
        error("compose", [{"sample_rate": 192001}], "a sample rate above 192000"),
        error("compose", [{"sample_rate": 44100.5}], "a sample rate that is not whole"),
        error("compose", [{"seed": -1}], "a negative seed"),
        error("compose", [{"seed": 4294967296}], "a seed above 2^32 - 1"),
        error("compose", [{"seed": 1.5}], "a seed that is not whole"),
        error("compose", [{"species": "rabbit"}], "an unknown species"),
        error("compose", [{"tempo": 120}], "an unknown option"),
        error("compose", [{k: 600.0 for k in SHORT} | {"sample_rate": 192000}], "a piece too long for its sample rate"),
        error("compose", [{"trace": {"t": [0.0], "values": [0.5]}}], "a trace of one sample"),
        error(
            "compose", [{"trace": {"t": [0.0, 1.0, 2.0], "values": [0.5, 0.5]}}], "a trace with fewer values than times"
        ),
        error(
            "compose",
            [{"trace": {"t": [0.0, 5.0, 5.0], "values": [0.1, 0.9, 0.1]}}],
            "a trace whose times do not increase",
        ),
        error("compose", [{"trace": {"t": [0.0, 5.0], "values": [0.1, 1.5]}}], "a trace that is not normalised"),
        error("compose", [{"trace": {"t": [0.0, 0.5], "values": [0.1, 0.9]}}], "a trace shorter than 1 s"),
        error("compose", [[]], "options given as an array, not an object"),
        error("mix", [[]], "a piece given as an array, not an object"),
        error(
            "score_csv",
            [[["I Approach", "an event", "1 Hz", 1.0, "a mapping", []]]],
            "a score row given as an array of its fields, not an object",
        ),
        error("score_csv", [{}], "score rows given as an object, not an array"),
    ]
    # A small piece to break: one layer of notes and one continuous layer of a short, low-rate piece.
    whole = compose(SHORT | {"sample_rate": 300})
    small = whole | {
        "series": whole["series"][:1],
        "score": [],
        "plan": whole["plan"] | {"layers": whole["plan"]["layers"][:1]},
    }

    def broken(note_: str, change, fns=("mix",), base=small) -> None:
        bad = json.loads(json.dumps(base))
        change(bad)
        out.extend(error(fn, [bad], note_) for fn in fns)

    both = ("mix", "render")
    broken("a layer in a movement that does not exist", lambda p: p["plan"]["layers"][0].update(movement=4), both)
    broken("a fade of 0 s inside a layer", lambda p: p["plan"]["layers"][0]["sound"].update(ramp_s=0.0))
    broken("a pan position outside [-1, 1]", lambda p: p["plan"]["layers"][0].update(pan=1.5))
    broken("a sample rate below 200", lambda p: p["plan"].update(sample_rate=100), both)
    broken(
        "a movement that starts before the one before it ends", lambda p: p["plan"]["movements"][1].update(start_s=1.0)
    )
    broken("a movement of 0 s", lambda p: p["plan"]["movements"][2].update(duration_s=0.0))
    broken("a note before audio time 0", lambda p: p["series"][0]["mapping"]["time"].update(offset_s=-100.0), both)
    broken(
        "a note that ends after the piece", lambda p: p["series"][0]["mapping"]["duration_s"].update(value=500.0), both
    )
    broken("a reverb share above 1", lambda p: p["plan"]["master"].update(reverb_mix=1.5))
    broken("an unknown kind of sound", lambda p: p["plan"]["layers"][0]["sound"].update(kind="organ"))
    broken("a missing field", lambda p: p["plan"].pop("master"), both)
    broken("a blank title (sonification-core's manifest rule)", lambda p: p["info"].update(title=" "), ("render",))
    broken("a flutter depth above 1", lambda p: p["plan"]["layers"][0]["sound"].update(depth=1.5))
    broken("a peak ceiling above full scale", lambda p: p["plan"]["master"].update(peak_ceiling_dbfs=6.0))
    # The same piece with the drone as its one continuous layer.
    drone = [layer for layer in whole["plan"]["layers"] if layer["sound"]["kind"] == "drone"]
    droning = small | {"plan": whole["plan"] | {"layers": drone}}
    broken("a drone without partials", lambda p: p["plan"]["layers"][0]["sound"].update(partials=[]), base=droning)
    broken(
        "a drone of more than 64 partials",
        lambda p: p["plan"]["layers"][0]["sound"].update(partials=[0.01] * 65),
        base=droning,
    )
    return out


if __name__ == "__main__":
    write(
        "compose",
        "compose against the earlier piece's composition, with the documented changes.",
        compositions(),
        CLOSE,
    )
    mixes, hashes = renders()
    write(
        "mix", "mix against the earlier piece's sound, movement by movement, with the documented changes.", mixes, CLOSE
    )
    write("render", "render: the manifest of the notes and the full mix's record, with exact SHA-256s.", hashes, CLOSE)
    write("score", "score_csv against Python's csv.writer.", scores())
    write("errors", "Invalid input is rejected with an error in every binding.", errors())
