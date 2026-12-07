// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Rendering: the notes through sonification-core, the continuous layers, the
//! movements' fades and the master chain.

use crate::compose::Piece;
use crate::curve::{Curves, curves, interp};
use crate::plan::{Frames, Layer, Plan, Sound};
use crate::record::Record;
use crate::{GenesisError, Result, require};
use audio_safety_math::normalize;
use pitch_math::{harmonic, octave_transpose};
use signal_core::{
    additive, box_lowpass, fade, mix_into, osc, osc_sweep, pan, pink_noise, reverb, write_wav,
};
use sonification_core::{Event, Manifest, RenderSettings, write_manifest};
use std::f64::consts::FRAC_2_PI;
use synthesis_theory::{heartbeat, soft_voice};

/// The rows of signal-core's pink noise and the passes of its low-pass, as in
/// the earlier piece (`lifesound.py`'s defaults).
const PINK_ROWS: u32 = 16;
const LOWPASS_PASSES: u32 = 3;

/// Added to a noise's peak before it is divided by it, so that silence stays silence.
const PEAK_FLOOR: f64 = 1e-9;

/// `clip((t − from) / over, 0, 1)`: a linear ramp that starts at `from` and lasts `over`.
fn ramp(t: f64, from: f64, over: f64) -> f64 {
    ((t - from) / over).clamp(0.0, 1.0)
}

/// A triangle wave from a sine wave's sample `s = sin φ`: `(2/π)·asin(s)`,
/// which rises and falls linearly between −1 and 1 with the sine's period.
///
/// signal-core's oscillators are sines only; the earlier piece's sperm voices
/// are triangles, built here from signal-core's sine until signal-core has a
/// triangle of its own.
fn triangle(s: f64) -> f64 {
    FRAC_2_PI * s.asin()
}

/// Low-passed pink noise for a whole movement of `d` seconds.
fn noise(d: f64, sr: u32, seed: u64, cutoff_hz: f64) -> Result<Vec<f64>> {
    let pink = pink_noise(d, sr, seed, PINK_ROWS)?;
    Ok(box_lowpass(&pink, 1, cutoff_hz, sr, LOWPASS_PASSES)?)
}

/// Divides `x` by its peak plus [`PEAK_FLOOR`].
fn to_peak(x: &mut [f64]) {
    let scale = x.iter().fold(0.0_f64, |m, v| m.max(v.abs())) + PEAK_FLOOR;
    x.iter_mut().for_each(|v| *v /= scale);
}

/// The mono signal of a continuous layer for its whole movement: `n` samples,
/// `d` seconds, by the formulas of [`Sound`].
fn sound(
    layer: &Layer,
    d: f64,
    n: usize,
    plan: &Plan,
    driven: Option<&Curves>,
) -> Result<Vec<f64>> {
    let sr = plan.sample_rate;
    let rate = f64::from(sr);
    let t = |i: usize| i as f64 / rate;
    let speedup = plan.activation.speedup;
    let curves = || driven.ok_or_else(|| GenesisError::new("activation", 0.0, "present"));
    Ok(match &layer.sound {
        Sound::Flutter {
            beat_hz,
            octaves,
            depth,
            enter_s,
            leave_s,
            ramp_s,
            switch,
        } => {
            // (beat rate, carrier pitch) before and after the switch.
            let before = (*beat_hz, octave_transpose(*beat_hz, *octaves)?);
            let after = match switch {
                Some(s) => Some((s.at_s, s.beat_hz, octave_transpose(s.beat_hz, *octaves)?)),
                None => None,
            };
            let rates = |i: usize| match after {
                Some((at_s, beat, pitch)) if t(i) > at_s => (beat, pitch),
                _ => before,
            };
            let beat: Vec<f64> = (0..n).map(|i| rates(i).0).collect();
            let pitch: Vec<f64> = (0..n).map(|i| rates(i).1).collect();
            let (flutter, carrier) = (osc_sweep(&beat, sr, 0.0)?, osc_sweep(&pitch, sr, 0.0)?);
            (0..n)
                .map(|i| {
                    let gate = ramp(t(i), *enter_s, *ramp_s) * ramp(*leave_s, t(i), *ramp_s);
                    triangle(carrier[i]) * ((1.0 - depth) + depth * flutter[i]) * gate
                })
                .collect()
        }
        Sound::Swell { hz, rise_s } => {
            let sine = osc(*hz, d, sr, 0.0)?;
            (0..n)
                .map(|i| sine[i] * ramp(t(i), d - rise_s, *rise_s))
                .collect()
        }
        Sound::Drone {
            hz,
            partials,
            flutter_hz,
            flutter_depth,
            rise_s,
        } => {
            let tone = additive(*hz, d, partials, sr, None)?;
            let flutter = osc(*flutter_hz, d, sr, 0.0)?;
            (0..n)
                .map(|i| {
                    tone[i]
                        * (1.0 - flutter_depth * (0.5 + 0.5 * flutter[i]))
                        * ramp(t(i), 0.0, *rise_s)
                })
                .collect()
        }
        Sound::Pad {
            chord_hz,
            partials,
            floor,
            exponent,
            exponent_step,
            ..
        } => {
            let c = curves()?;
            let level: Vec<f64> = (0..n)
                .map(|i| floor + interp(t(i) * speedup, &c.t, &c.ca))
                .collect();
            let mut out = vec![0.0; n];
            for k in 0..*partials {
                let (order, power) = (f64::from(k + 1), exponent + exponent_step * f64::from(k));
                let amp: Vec<f64> = level.iter().map(|x| x.powf(power) / order).collect();
                for &note in chord_hz {
                    let partial = osc(harmonic(note, i64::from(k + 1))?, d, sr, 0.0)?;
                    for ((o, a), s) in out.iter_mut().zip(&amp).zip(&partial) {
                        *o += a * s;
                    }
                }
            }
            out
        }
        Sound::Shimmer { hz, amps } => {
            let c = curves()?;
            let mut tone = vec![0.0; n];
            for (f, a) in hz.iter().zip(amps) {
                for (o, s) in tone.iter_mut().zip(osc(*f, d, sr, 0.0)?) {
                    *o += a * s;
                }
            }
            (0..n)
                .map(|i| tone[i] * interp(t(i) * speedup, &c.grid, &c.activity))
                .collect()
        }
        Sound::Harmonic {
            hz,
            phase,
            enter_s,
            rise_s,
        } => {
            let sine = osc(*hz, d, sr, *phase)?;
            (0..n)
                .map(|i| sine[i] * ramp(t(i), *enter_s, *rise_s))
                .collect()
        }
        Sound::Breath {
            cutoff_hz,
            noise_seed,
            enter_s,
            rise_s,
            swell_hz,
            swell_depth,
        } => {
            let mut x = noise(d, sr, *noise_seed, *cutoff_hz)?;
            let swell = osc(*swell_hz, d, sr, 0.0)?;
            for (i, v) in x.iter_mut().enumerate() {
                *v *=
                    ramp(t(i), *enter_s, *rise_s) * ((1.0 - swell_depth) + swell_depth * swell[i]);
            }
            to_peak(&mut x);
            x
        }
        Sound::Whoosh {
            cutoff_hz,
            noise_seed,
            rise_s,
        } => {
            let mut x = noise(d, sr, *noise_seed, *cutoff_hz)?;
            to_peak(&mut x);
            for (i, v) in x.iter_mut().enumerate() {
                *v *= ramp(t(i), 0.0, *rise_s);
            }
            x
        }
        Sound::Heartbeat { bpm, hz } => heartbeat(*bpm, d, sr, *hz)?,
        Sound::Voice {
            hz,
            vibrato_hz,
            vibrato_cents,
        } => soft_voice(*hz, d, sr, *vibrato_hz, *vibrato_cents)?,
    })
}

/// What is checked before any audio is made: where the movements lie, that
/// every one of `events` is over by the end of the gap after the last
/// movement, and the settings the mix reads.
fn prepare(plan: &Plan, events: &[Event]) -> Result<Frames> {
    let frames = plan.frames_holding(events)?;
    plan.check_settings()?;
    Ok(frames)
}

/// The full mix for `plan`, whose movements lie at `frames`, given the render
/// of its events (`notes`, interleaved stereo from audio time 0, no longer
/// than the dry mix): the continuous layers are added, every movement is
/// multiplied by its closing fade, the gaps are silenced, and the master
/// chain runs.
fn mix_from(plan: &Plan, frames: &Frames, mut notes: Vec<f64>) -> Result<Vec<f64>> {
    let sr = plan.sample_rate;
    notes.resize(2 * frames.total, 0.0);
    let mut buf = notes;
    let follows = |l: &Layer| matches!(l.sound, Sound::Pad { .. } | Sound::Shimmer { .. });
    let driven = if plan.layers.iter().any(follows) {
        let speedup = plan.activation.speedup;
        require(
            speedup.is_finite() && speedup > 0.0,
            "speedup",
            speedup,
            "a finite number greater than 0",
        )?;
        Some(curves(
            &plan.activation.params,
            plan.activation.trace.as_ref(),
        )?)
    } else {
        None
    };
    for layer in &plan.layers {
        let m = &plan.movements[layer.movement];
        let x = sound(
            layer,
            m.duration_s,
            frames.lens[layer.movement],
            plan,
            driven.as_ref(),
        )?;
        let positions = match layer.sound {
            Sound::Pad { spread, .. } => vec![layer.pan - spread, layer.pan + spread],
            _ => vec![layer.pan],
        };
        for position in positions {
            mix_into(&mut buf, &pan(&x, position)?, 2, m.start_s, layer.gain, sr)?;
        }
    }
    let rate = f64::from(sr);
    let mut silent_from = 0;
    for ((m, &start), &len) in plan.movements.iter().zip(&frames.starts).zip(&frames.lens) {
        buf[2 * silent_from..2 * start].fill(0.0);
        if m.fade_out_s > 0.0 {
            let stereo = buf[2 * start..2 * (start + len)].chunks_exact_mut(2);
            for (i, frame) in stereo.enumerate() {
                let gain = ramp(m.duration_s, i as f64 / rate, m.fade_out_s);
                frame[0] *= gain;
                frame[1] *= gain;
            }
        }
        silent_from = start + len;
    }
    buf[2 * silent_from..].fill(0.0);
    let master = &plan.master;
    let wet = reverb(
        &buf,
        2,
        master.reverb_t60_s,
        master.reverb_mix,
        sr,
        master.reverb_seed,
    )?;
    drop(buf);
    let faded = fade(&wet, 2, master.fade_in_s, master.fade_out_s, sr)?;
    drop(wet);
    Ok(normalize(
        &faded,
        2,
        master.target_rms_dbfs,
        master.peak_ceiling_dbfs,
        sr,
    )?)
}

/// The settings sonification-core renders the events with.
fn settings(plan: &Plan) -> RenderSettings {
    RenderSettings {
        sample_rate: plan.sample_rate,
        seed: plan.seed,
    }
}

/// The full mix of `events` and `plan` as samples. Nothing is rendered for a
/// plan that cannot be used or for a note that would end after the piece.
fn mix_events(plan: &Plan, events: &[Event]) -> Result<Vec<f64>> {
    let frames = prepare(plan, events)?;
    let notes = sonification_core::render(events, &settings(plan))?;
    mix_from(plan, &frames, notes)
}

/// The full mix of `events` and `plan`, as samples and as a 16-bit WAV file.
fn mix_wav(plan: &Plan, events: &[Event]) -> Result<(Vec<f64>, Vec<u8>)> {
    let full = mix_events(plan, events)?;
    let wav = write_wav(&full, 2, plan.sample_rate, plan.master.dither_seed)?;
    Ok((full, wav))
}

/// The full mix of the piece as samples: interleaved stereo
/// (`[l0, r0, l1, r1, …]`) at the plan's sample rate, as long as the
/// movements, the gap after each and the reverb's tail.
///
/// The notes are rendered by sonification-core, the continuous layers are
/// added, each movement is multiplied by its closing fade, and the master
/// chain runs: signal-core's `reverb` and `fade`, then audio-safety-math's
/// `normalize` (a 12 Hz high-pass, then the target RMS level unless the peak
/// ceiling binds). The same piece gives the same samples on one build.
/// Another build (WebAssembly, or another platform's `sin`, `exp` and `pow`)
/// can differ in the last bits.
///
/// Three things are errors before any audio is made: movements that give
/// the piece no length, a setting this crate checks itself (a layer's
/// movement, gain, fades, depths and counts, the peak ceiling), and a note
/// that would end after the gap that follows the last movement. A parameter
/// that only the synthesis underneath rejects (a pitch of 0 in a pad or a
/// heartbeat, say) is an error when its layer is played, after the notes.
pub fn mix(piece: &Piece) -> Result<Vec<f64>> {
    mix_events(&piece.plan, &piece.events()?)
}

/// What [`render`] returns: the manifest of the notes (as a value and as the
/// text to write), the two WAV files and the record that ties them together.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    /// The sonification manifest of the piece's notes (sonification-core's
    /// `write_manifest`): every event with its data value and claim id.
    pub manifest: Manifest,
    /// The manifest as JSON text, as `Manifest::to_json` writes it. The record
    /// holds the SHA-256 of exactly this text: write it to a file unchanged,
    /// and give it to [`check`](crate::check).
    pub manifest_json: String,
    /// The notes alone, as the 16-bit WAV file whose SHA-256 the manifest
    /// records: the events stem.
    pub stem_wav: Vec<u8>,
    /// The full mix as a 16-bit stereo WAV file.
    pub wav: Vec<u8>,
    /// The piece's record: its render settings and the SHA-256 of the
    /// manifest and of both WAV files.
    pub record: Record,
}

/// Renders the piece: the manifest and the events stem from
/// sonification-core's `write_manifest`, the full mix ([`mix`]) as a 16-bit
/// WAV file written by signal-core's `write_wav`, and the [`Record`].
///
/// The same piece gives the same bytes on one build. A full-length piece at
/// 44.1 kHz holds some 13 million stereo frames; the README gives the time
/// and memory it takes.
pub fn render(piece: &Piece) -> Result<Rendered> {
    // What `mix` refuses is refused here before the notes are played for the stem.
    prepare(&piece.plan, &piece.events()?)?;
    let (manifest, stem_wav) = write_manifest(&piece.info, &piece.series, &settings(&piece.plan))?;
    let events: Vec<Event> = manifest.events().cloned().collect();
    let (full, wav) = mix_wav(&piece.plan, &events)?;
    let manifest_json = manifest.to_json()?;
    let record = Record::new(piece, &manifest, &manifest_json, &full, &wav)?;
    Ok(Rendered {
        manifest,
        manifest_json,
        stem_wav,
        wav,
        record,
    })
}

/// Renders the full mix again from a record and its manifest, as the WAV file
/// [`render`] writes: the manifest's events through sonification-core, then
/// the record's plan. The manifest must have the plan's sample rate and seed.
///
/// On the build that rendered the piece this gives the same bytes;
/// [`check`](crate::check) compares them.
pub fn rebuild(record: &Record, manifest: &Manifest) -> Result<Vec<u8>> {
    Ok(rebuild_mix(record, manifest)?.1)
}

/// [`rebuild`], with the full mix as samples too.
pub(crate) fn rebuild_mix(record: &Record, manifest: &Manifest) -> Result<(Vec<f64>, Vec<u8>)> {
    let (plan, rendered) = (&record.plan, manifest.settings());
    plan.rendered_at(rendered.sample_rate)?;
    require(
        rendered.seed == plan.seed,
        "seed",
        rendered.seed as f64,
        "the seed of the record's plan",
    )?;
    let events: Vec<Event> = manifest.events().cloned().collect();
    mix_wav(plan, &events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_and_triangles() {
        assert_eq!(ramp(1.0, 2.0, 4.0), 0.0);
        assert_eq!(ramp(3.0, 2.0, 4.0), 0.25);
        assert_eq!(ramp(9.0, 2.0, 4.0), 1.0);
        assert!(ramp(1.0, 1.0, 0.0).is_nan());
        // The triangle is linear in the sine's phase: asin(sin φ) = φ on [-π/2, π/2].
        for (phase, want) in [
            (0.0, 0.0),
            (0.5, 1.0 / std::f64::consts::PI),
            (-1.0, -FRAC_2_PI),
        ] {
            assert!((triangle(f64::sin(phase)) - want).abs() < 1e-15);
        }
        assert_eq!((triangle(1.0), triangle(-1.0)), (1.0, -1.0));
        let mut x = [0.5, -2.0, 1.0];
        to_peak(&mut x);
        assert!((x[1] + 1.0).abs() < 1e-9 && x[1] > -1.0);
        let mut silence = [0.0; 4];
        to_peak(&mut silence);
        assert_eq!(silence, [0.0; 4]);
    }
}
