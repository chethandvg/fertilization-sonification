// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The render settings of the piece: its movements, its continuous layers and
//! its master chain.

use crate::options::{MAX_MOVEMENT_S, Trace, rate_in_range};
use crate::{GenesisError, Result, require};
use egg_activation_models::EggActivationParams;
use serde::{Deserialize, Serialize};
use signal_core::{MAX_SAMPLES, n_samples};
use sonification_core::Event;

/// The silence after every movement, in seconds.
pub(crate) const GAP_S: f64 = 1.5;

/// The reverb's 60 dB decay time, in seconds: the length of the piece's tail.
pub(crate) const REVERB_T60_S: f64 = 3.0;

/// The most partials, chord notes or oscillators one layer may ask for.
const MAX_VOICES: usize = 64;

/// One movement: where it starts in the audio and how it ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Movement {
    /// The movement's name, such as `II Activation`.
    pub name: String,
    /// When it starts in the audio, in seconds: a whole number of frames.
    pub start_s: f64,
    /// Its length in seconds; `n_samples(duration_s, sample_rate)` frames.
    pub duration_s: f64,
    /// The length of the linear fade at its end, in seconds (0 for none):
    /// every sound of the movement, notes included, is multiplied by
    /// `clip((duration_s − t) / fade_out_s, 0, 1)`.
    pub fade_out_s: f64,
}

/// What drives movement II: the egg-model parameters and, if the calcium was
/// measured rather than modelled, the trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activation {
    /// The parameters of egg-activation-models (its seed already includes the
    /// piece's seed). With a measured trace they still set the CaMKII decoder.
    pub params: EggActivationParams,
    /// The measured calcium trace, if one replaces the model's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
    /// The real time the calcium trace spans, in seconds.
    pub real_span_s: f64,
    /// Real seconds per audio second in movement II: `real_span_s` divided by
    /// the movement's length.
    pub speedup: f64,
}

/// The change of a sperm voice's beat rate during the final approach.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Switch {
    /// When the beat rate changes, in seconds from the movement's start.
    pub at_s: f64,
    /// The beat rate after the change, in hertz.
    pub beat_hz: f64,
}

/// The sound of a continuous layer and its parameters. In the formulas, `t`
/// is the time since the movement's start (sample `i` is at `t = i / sr`),
/// `D` is the movement's length, `osc(f)` is signal-core's phase-accumulating
/// sine `sin(2π·f·(i + 1)/sr)`, and `clip(x) = min(max(x, 0), 1)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Sound {
    /// A sperm voice: a triangle wave `(2/π)·asin(osc(f·2^octaves))` whose
    /// loudness flutters at the beat rate itself, `(1 − depth) + depth·osc(f)`,
    /// gated by `clip((t − enter_s)/ramp_s)·clip((leave_s − t)/ramp_s)`. `f` is
    /// `beat_hz`, or `switch.beat_hz` once `t > switch.at_s`; the phases are
    /// integrated (signal-core's `osc_sweep`), so the change does not click.
    Flutter {
        /// The flagellar beat rate, in hertz.
        beat_hz: f64,
        /// Octaves between the beat rate and the carrier's pitch.
        octaves: i64,
        /// The depth of the loudness flutter, from 0 to 1.
        depth: f64,
        /// When the voice starts to fade in, in seconds.
        enter_s: f64,
        /// When the voice has faded out, in seconds.
        leave_s: f64,
        /// The length of the fade in and of the fade out, in seconds.
        ramp_s: f64,
        /// The change to another beat rate, if the voice has one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        switch: Option<Switch>,
    },
    /// A sine that swells in at the movement's end: `osc(hz)·clip((t − (D − rise_s))/rise_s)`.
    Swell {
        /// The sine's frequency, in hertz.
        hz: f64,
        /// The length of the swell, in seconds.
        rise_s: f64,
    },
    /// A drone of harmonics (signal-core's `additive(hz, D, partials)`) whose
    /// loudness flutters, `1 − flutter_depth·(0.5 + 0.5·osc(flutter_hz))`, and
    /// which fades in as `clip(t / rise_s)`.
    Drone {
        /// The fundamental, in hertz.
        hz: f64,
        /// The amplitudes of harmonics 1, 2, 3, …: from 1 to 64 of them.
        partials: Vec<f64>,
        /// The rate of the loudness flutter, in hertz.
        flutter_hz: f64,
        /// The depth of the loudness flutter, from 0 to 1.
        flutter_depth: f64,
        /// The length of the fade in, in seconds.
        rise_s: f64,
    },
    /// A chord whose loudness and brightness follow the calcium trace `c` on
    /// the audio clock (`c` interpolated linearly at `t · speedup`): harmonic
    /// `k` (from 0) of every chord note is
    /// `(floor + c)^(exponent + exponent_step·k) / (k + 1) · osc(note·(k + 1))`.
    /// The sum is panned to `pan − spread` and to `pan + spread`.
    Pad {
        /// The chord's notes, in hertz.
        chord_hz: Vec<f64>,
        /// The number of harmonics of each note, from 1 to 64.
        partials: u32,
        /// The level added to the calcium trace, so that the pad never falls
        /// silent: 0 or more.
        floor: f64,
        /// The exponent of the first harmonic: 0 or more.
        exponent: f64,
        /// How much the exponent grows with each harmonic (0 or more): higher
        /// harmonics need more calcium, so the pad brightens with it.
        exponent_step: f64,
        /// Half the width between the two pan positions.
        spread: f64,
    },
    /// Sines whose loudness is the CaMKII activity `A` on the audio clock (`A`
    /// interpolated linearly at `t · speedup`): `A · Σ amps[j]·osc(hz[j])`.
    Shimmer {
        /// The sines' frequencies, in hertz.
        hz: Vec<f64>,
        /// The sines' amplitudes.
        amps: Vec<f64>,
    },
    /// One harmonic of the cleavage chord: signal-core's `osc(hz)` with the
    /// starting phase `phase`, faded in as `clip((t − enter_s)/rise_s)`.
    Harmonic {
        /// The harmonic's frequency, in hertz.
        hz: f64,
        /// The starting phase, in radians.
        phase: f64,
        /// When the harmonic enters, in seconds.
        enter_s: f64,
        /// The length of the fade in, in seconds.
        rise_s: f64,
    },
    /// Low-passed pink noise that breathes in: signal-core's
    /// `box_lowpass(pink_noise(D, seed = noise_seed), cutoff_hz)` times
    /// `clip((t − enter_s)/rise_s)·((1 − swell_depth) + swell_depth·osc(swell_hz))`,
    /// then divided by its peak plus 10⁻⁹.
    Breath {
        /// The low-pass cutoff, in hertz.
        cutoff_hz: f64,
        /// The seed of the pink noise.
        noise_seed: u64,
        /// When the noise starts to fade in, in seconds.
        enter_s: f64,
        /// The length of the fade in, in seconds.
        rise_s: f64,
        /// The rate of the slow swell, in hertz.
        swell_hz: f64,
        /// The depth of the slow swell, from 0 to 1.
        swell_depth: f64,
    },
    /// Low-passed pink noise: `box_lowpass(pink_noise(D, seed = noise_seed), cutoff_hz)`
    /// divided by its peak plus 10⁻⁹, faded in as `clip(t / rise_s)`.
    Whoosh {
        /// The low-pass cutoff, in hertz.
        cutoff_hz: f64,
        /// The seed of the pink noise.
        noise_seed: u64,
        /// The length of the fade in, in seconds.
        rise_s: f64,
    },
    /// A steady lub-dub heartbeat for the whole movement: synthesis-theory's
    /// `heartbeat(bpm, D, sr, hz)`.
    Heartbeat {
        /// Beats per minute.
        bpm: f64,
        /// The pitch the thumps glide down from, in hertz.
        hz: f64,
    },
    /// A held soft voice for the whole movement: synthesis-theory's
    /// `soft_voice(hz, D, sr, vibrato_hz, vibrato_cents)`.
    Voice {
        /// The voice's pitch, in hertz.
        hz: f64,
        /// The vibrato rate, in hertz.
        vibrato_hz: f64,
        /// The vibrato depth, in cents.
        vibrato_cents: f64,
    },
}

/// A continuous layer: a sound that is not a discrete note. It is a render
/// setting of the piece, not an event of the manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// The layer's name, such as `calcium pad`.
    pub name: String,
    /// The index of its movement in [`Plan::movements`], from 0.
    pub movement: usize,
    /// The claim ids of the data and assumptions that drive the layer.
    pub claims: Vec<String>,
    /// The linear gain the sound is mixed with.
    pub gain: f64,
    /// The pan position, −1 (left) to 1 (right), by signal-core's equal-power `pan`.
    pub pan: f64,
    /// The sound and its parameters.
    pub sound: Sound,
}

/// The master chain, applied to the whole piece after the movements' fades.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Master {
    /// The silence after every movement, in seconds.
    pub gap_s: f64,
    /// The reverb's 60 dB decay time (signal-core's `reverb`), in seconds.
    pub reverb_t60_s: f64,
    /// The reverb's wet share, from 0 to 1.
    pub reverb_mix: f64,
    /// The seed of the reverb's impulse response.
    pub reverb_seed: u64,
    /// The fade in at the start of the piece (signal-core's `fade`), in seconds.
    pub fade_in_s: f64,
    /// The fade out at the end of the piece, in seconds.
    pub fade_out_s: f64,
    /// The RMS level audio-safety-math's `normalize` aims for, in dBFS, after
    /// its 12 Hz high-pass.
    pub target_rms_dbfs: f64,
    /// The peak level `normalize` never exceeds, in dBFS: 0 (full scale) or
    /// below, so that the 16-bit file never clips.
    pub peak_ceiling_dbfs: f64,
    /// The seed of the 16-bit WAV file's dither (signal-core's `write_wav`).
    pub dither_seed: u64,
}

/// The render settings of the piece: everything about the full mix that the
/// sonification manifest does not hold.
///
/// The full mix is built in four steps. (1) The manifest's events are
/// rendered by sonification-core (`render` with `sample_rate` and `seed`).
/// (2) Every continuous layer is added at its movement's start, panned and
/// scaled by its gain. (3) Every movement is multiplied by its closing fade,
/// and the gaps after the movements are silent. (4) The master chain runs:
/// reverb, a fade in and out, and loudness normalisation.
///
/// Every random stream is seeded with the piece's `seed` plus a constant: 5
/// for the sperm voices, 11 for the egg model, 21 and 33 for the two noises,
/// 7 for the reverb and 3 for the dither of the full mix; the events' WAV file
/// is dithered with `seed` itself. One stream is shared: the notes and delays
/// of the zinc sparks' chimes are drawn from a generator with the egg model's
/// seed (`seed` + 11), as in the earlier piece, so they are the same uniform
/// numbers that jitter the model's spike intervals, not independent draws.
/// The derived seeds are stored where they are used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Samples per second.
    pub sample_rate: u32,
    /// The piece's seed, which is also the seed sonification-core renders the events with.
    pub seed: u64,
    /// The movements, in order.
    pub movements: Vec<Movement>,
    /// What drives movement II.
    pub activation: Activation,
    /// The continuous layers, in the order they are mixed.
    pub layers: Vec<Layer>,
    /// The master chain.
    pub master: Master,
}

/// Where the movements lie in the dry mix, in frames.
pub(crate) struct Frames {
    /// Each movement's first frame.
    pub starts: Vec<usize>,
    /// Each movement's length.
    pub lens: Vec<usize>,
    /// The length of the dry mix: the last movement's end plus the gap.
    pub total: usize,
    /// The length of the reverb's impulse response, which is at least one
    /// frame; the full mix is `total + tail − 1` frames long.
    pub tail: usize,
}

fn positive(name: &'static str, x: f64) -> Result<f64> {
    require(
        x.is_finite() && x > 0.0,
        name,
        x,
        "a finite number greater than 0",
    )
}

fn finite(name: &'static str, x: f64) -> Result<f64> {
    require(x.is_finite(), name, x, "a finite number")
}

fn count(name: &'static str, n: usize) -> Result<()> {
    require(
        (1..=MAX_VOICES).contains(&n),
        name,
        n as f64,
        &format!("from 1 to {MAX_VOICES} in number"),
    )
    .map(drop)
}

/// A depth or share: a number from 0 to 1.
fn unit(name: &'static str, x: f64) -> Result<f64> {
    require((0.0..=1.0).contains(&x), name, x, "a number from 0 to 1")
}

/// A finite number of 0 or more.
fn not_negative(name: &'static str, x: f64) -> Result<f64> {
    require(
        x.is_finite() && x >= 0.0,
        name,
        x,
        "a finite number of 0 or more",
    )
}

impl Sound {
    /// Checks the parameters that this crate's own formulas divide by, loop
    /// over or raise to a power: fades longer than 0; from 1 to 64 partials,
    /// chord notes or sines, and as many finite amplitudes as sines; depths
    /// from 0 to 1; a pad's floor and exponents of 0 or more. The synthesis
    /// functions underneath check what they need when the layer is played: a
    /// pitch above 0 for a sperm voice, a pad, a heartbeat and a held voice, a
    /// cutoff and a tempo above 0, a seed they can use. A plain sine (a swell,
    /// a drone, a shimmer, a harmonic, and every flutter, swell and vibrato
    /// rate) takes any finite frequency, 0 and below included.
    pub(crate) fn check(&self) -> Result<()> {
        match self {
            Self::Flutter {
                depth,
                enter_s,
                leave_s,
                ramp_s,
                switch,
                ..
            } => {
                unit("depth", *depth)?;
                finite("enter_s", *enter_s)?;
                finite("leave_s", *leave_s)?;
                positive("ramp_s", *ramp_s)?;
                switch.map_or(Ok(0.0), |s| finite("at_s", s.at_s)).map(drop)
            }
            Self::Swell { rise_s, .. } | Self::Whoosh { rise_s, .. } => {
                positive("rise_s", *rise_s).map(drop)
            }
            Self::Drone {
                partials,
                flutter_depth,
                rise_s,
                ..
            } => {
                count("partials", partials.len())?;
                unit("flutter_depth", *flutter_depth)?;
                positive("rise_s", *rise_s).map(drop)
            }
            Self::Pad {
                chord_hz,
                partials,
                floor,
                exponent,
                exponent_step,
                spread,
            } => {
                count("chord_hz", chord_hz.len())?;
                count("partials", *partials as usize)?;
                not_negative("floor", *floor)?;
                not_negative("exponent", *exponent)?;
                not_negative("exponent_step", *exponent_step)?;
                finite("spread", *spread).map(drop)
            }
            Self::Shimmer { hz, amps } => {
                count("hz", hz.len())?;
                require(
                    amps.len() == hz.len(),
                    "amps",
                    amps.len() as f64,
                    "as long as hz",
                )?;
                amps.iter().try_for_each(|a| finite("amps", *a).map(drop))
            }
            Self::Harmonic {
                enter_s, rise_s, ..
            } => {
                finite("enter_s", *enter_s)?;
                positive("rise_s", *rise_s).map(drop)
            }
            Self::Breath {
                enter_s,
                rise_s,
                swell_depth,
                ..
            } => {
                finite("enter_s", *enter_s)?;
                unit("swell_depth", *swell_depth)?;
                positive("rise_s", *rise_s).map(drop)
            }
            Self::Heartbeat { .. } | Self::Voice { .. } => Ok(()),
        }
    }
}

impl Plan {
    /// Where the movements lie, checked: a sample rate from
    /// [`MIN_SAMPLE_RATE`](crate::MIN_SAMPLE_RATE) to
    /// [`MAX_SAMPLE_RATE`](crate::MAX_SAMPLE_RATE), at least one movement, each
    /// starting at or after the end of the one before and at most
    /// [`MAX_MOVEMENT_S`] long, with a fade of 0 s or more, a reverb decay of
    /// more than half a sample (signal-core's `reverb` needs an impulse
    /// response of one frame or more, and exactly half a sample rounds to
    /// none), and a dry mix of at most signal-core's `MAX_SAMPLES / 2` frames
    /// with the reverb's tail.
    pub(crate) fn frames(&self) -> Result<Frames> {
        let sr = self.sample_rate;
        rate_in_range(sr)?;
        require(
            !self.movements.is_empty(),
            "movements",
            0.0,
            "at least one movement",
        )?;
        let (mut starts, mut lens) = (Vec::new(), Vec::new());
        let mut end = 0;
        for m in &self.movements {
            let start = n_samples(m.start_s, sr).map_err(|_| {
                GenesisError::new("start_s", m.start_s, "a finite time of at least 0")
            })?;
            require(
                start >= end,
                "start_s",
                m.start_s,
                "at or after the end of the movement before",
            )?;
            require(
                m.duration_s > 0.0 && m.duration_s <= MAX_MOVEMENT_S,
                "duration_s",
                m.duration_s,
                &format!("above 0 and at most {MAX_MOVEMENT_S} s"),
            )?;
            require(
                m.fade_out_s >= 0.0 && m.fade_out_s.is_finite(),
                "fade_out_s",
                m.fade_out_s,
                "a finite time of at least 0",
            )?;
            let len = n_samples(m.duration_s, sr)?;
            starts.push(start);
            lens.push(len);
            end = start + len;
        }
        let gap = self.master.gap_s;
        let gap_frames = n_samples(gap, sr)
            .ok()
            .filter(|_| gap <= MAX_MOVEMENT_S)
            .ok_or_else(|| {
                GenesisError::new("gap_s", gap, &format!("from 0 to {MAX_MOVEMENT_S} s"))
            })?;
        let total = end + gap_frames;
        let t60 = self.master.reverb_t60_s;
        let tail = n_samples(t60, sr)
            .ok()
            .filter(|&frames| frames >= 1)
            .ok_or_else(|| {
                let requirement = "a decay time of more than half a sample, short enough to render";
                GenesisError::new("reverb_t60_s", t60, requirement)
            })?;
        require(
            total + tail <= MAX_SAMPLES / 2,
            "movements",
            total as f64,
            "short enough that the piece fits in MAX_SAMPLES / 2 stereo frames",
        )?;
        Ok(Frames {
            starts,
            lens,
            total,
            tail,
        })
    }

    /// An error unless `sample_rate`, the rate a manifest's notes were
    /// rendered at, is this plan's. A record and a manifest at two rates do
    /// not belong together, and their notes cannot be measured against the
    /// piece in frames. The plan's own rate is checked first: a plan whose
    /// rate cannot be used is an error about that rate, not about the
    /// manifest's.
    pub(crate) fn rendered_at(&self, sample_rate: u32) -> Result<()> {
        rate_in_range(self.sample_rate)?;
        require(
            sample_rate == self.sample_rate,
            "sample_rate",
            f64::from(sample_rate),
            "the sample rate of the record's plan",
        )
        .map(drop)
    }

    /// [`frames`](Self::frames), for a plan whose notes are `events`: an
    /// error, before any audio is made, if one of them would end after the
    /// gap that follows the last movement when it is rendered at the plan's
    /// sample rate.
    ///
    /// sonification-core's `render` makes a buffer that ends where the latest
    /// note ends (each note starts at frame `n_samples(audio_s)` and is
    /// `n_samples(dur_s)` frames long), so a note that ran past the piece
    /// would be rendered in full, however long, before the mix could refuse
    /// it. A time that has no frame (negative, not finite) is left for
    /// sonification-core to reject under its own name.
    pub(crate) fn frames_holding<'a>(
        &self,
        events: impl IntoIterator<Item = &'a Event>,
    ) -> Result<Frames> {
        let frames = self.frames()?;
        let end_of = |e: &Event| {
            let start = n_samples(e.audio_s, self.sample_rate).ok()?;
            Some(start + n_samples(e.dur_s, self.sample_rate).ok()?)
        };
        let end = events.into_iter().filter_map(end_of).max().unwrap_or(0);
        require(
            end <= frames.total,
            "events",
            end as f64,
            "over, in frames, by the end of the gap after the last movement",
        )?;
        Ok(frames)
    }

    /// The length of the full mix in frames: the movements, the gap after the
    /// last of them and the reverb's tail, which is one frame short of
    /// `reverb_t60_s`. It is the `frames` of a rendered piece's
    /// [`Audio`](crate::Audio) block, known before anything is rendered. An
    /// error if the sample rate, the movements, the gap or the reverb's decay
    /// time cannot be used, as it is for [`mix`](crate::mix).
    pub fn frame_count(&self) -> Result<u64> {
        let frames = self.frames()?;
        Ok((frames.total + frames.tail - 1) as u64)
    }

    /// Checks the settings the mix reads: every layer's movement exists, its
    /// gain is finite and its sound's parameters pass [`Sound::check`], and
    /// the master's peak ceiling is a finite level of at most 0 dBFS.
    pub(crate) fn check_settings(&self) -> Result<()> {
        let ceiling = self.master.peak_ceiling_dbfs;
        require(
            ceiling.is_finite() && ceiling <= 0.0,
            "peak_ceiling_dbfs",
            ceiling,
            "a finite level of at most 0 dBFS (full scale)",
        )?;
        for layer in &self.layers {
            require(
                layer.movement < self.movements.len(),
                "movement",
                layer.movement as f64,
                "the index of one of the plan's movements",
            )?;
            finite("gain", layer.gain)?;
            layer.sound.check()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_read_and_write_tagged_json() {
        let sound = Sound::Flutter {
            beat_hz: 12.0,
            octaves: 4,
            depth: 0.45,
            enter_s: 1.0,
            leave_s: 9.0,
            ramp_s: 3.0,
            switch: None,
        };
        let json = serde_json::to_string(&sound).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"flutter","beat_hz":12.0,"octaves":4,"depth":0.45,"enter_s":1.0,"leave_s":9.0,"ramp_s":3.0}"#
        );
        assert_eq!(serde_json::from_str::<Sound>(&json).unwrap(), sound);
        assert!(serde_json::from_str::<Sound>(r#"{"kind":"organ"}"#).is_err());
        assert!(
            serde_json::from_str::<Sound>(r#"{"kind":"swell","hz":1,"rise_s":1,"x":0}"#).is_err()
        );
    }

    #[test]
    fn sounds_check_what_this_crate_divides_by() {
        let drone = |partials: Vec<f64>, flutter_depth: f64| Sound::Drone {
            hz: 41.2,
            partials,
            flutter_hz: 5.3,
            flutter_depth,
            rise_s: 6.0,
        };
        assert!(drone(vec![0.5; 64], 0.12).check().is_ok());
        let bad = [
            (
                Sound::Swell {
                    hz: 80.0,
                    rise_s: 0.0,
                },
                "rise_s",
            ),
            (
                Sound::Shimmer {
                    hz: vec![1.0, 2.0],
                    amps: vec![1.0],
                },
                "amps",
            ),
            (
                Sound::Pad {
                    chord_hz: vec![100.0],
                    partials: 65,
                    floor: 0.08,
                    exponent: 0.6,
                    exponent_step: 0.35,
                    spread: 0.15,
                },
                "partials",
            ),
            (
                Sound::Harmonic {
                    hz: 65.0,
                    phase: 1.0,
                    enter_s: f64::NAN,
                    rise_s: 0.6,
                },
                "enter_s",
            ),
            // A drone's partials are counted as a pad's are: none, or more than 64.
            (drone(vec![], 0.12), "partials"),
            (drone(vec![0.5; 65], 0.12), "partials"),
            (drone(vec![0.5], 1.5), "flutter_depth"),
            (
                Sound::Pad {
                    chord_hz: vec![100.0],
                    partials: 6,
                    floor: -1.0,
                    exponent: 0.6,
                    exponent_step: 0.35,
                    spread: 0.15,
                },
                "floor",
            ),
            (
                Sound::Shimmer {
                    hz: vec![1.0],
                    amps: vec![f64::NAN],
                },
                "amps",
            ),
            (
                Sound::Flutter {
                    beat_hz: 12.0,
                    octaves: 4,
                    depth: 1e308,
                    enter_s: 1.0,
                    leave_s: 9.0,
                    ramp_s: 3.0,
                    switch: None,
                },
                "depth",
            ),
        ];
        for (sound, name) in bad {
            assert_eq!(sound.check().unwrap_err().name(), name);
        }
        assert!(
            Sound::Heartbeat {
                bpm: 72.0,
                hz: 38.0
            }
            .check()
            .is_ok()
        );
    }
}
