// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The inputs of the piece: species, an optional calcium trace, the movement
//! lengths, the seed and the sample rate.

use crate::plan::{GAP_S, REVERB_T60_S};
use crate::{GenesisError, Result, from_object, require, within};
use egg_activation_models::{load_trace_csv, whole};
use serde::{Deserialize, Deserializer, Serialize};
use signal_core::{MAX_SAMPLES, SR};

/// The shortest movement, in seconds: long enough that every note ends before
/// the next movement starts. The longest note of fixed length, the FM bell of
/// the first zinc spark, lasts 7 s, and the gap between movements 1.5 s; the
/// held voices of movement II are longer, but each ends exactly with its
/// movement.
pub const MIN_MOVEMENT_S: f64 = 6.0;

/// The longest movement, in seconds (ten minutes).
pub const MAX_MOVEMENT_S: f64 = 600.0;

/// The lowest sample rate, in samples per second. Rates this low alias every
/// sound; they are for tests and previews of the timing, not for listening.
pub const MIN_SAMPLE_RATE: u32 = 200;

/// The highest sample rate, in samples per second.
pub const MAX_SAMPLE_RATE: u32 = 192_000;

/// The level a calcium trace must rise through to count as a spike onset.
pub(crate) const SPIKE_THRESHOLD: f64 = 0.5;

/// `sample_rate` when it lies from [`MIN_SAMPLE_RATE`] to [`MAX_SAMPLE_RATE`].
pub(crate) fn rate_in_range(sample_rate: u32) -> Result<f64> {
    require(
        (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate),
        "sample_rate",
        f64::from(sample_rate),
        &format!("from {MIN_SAMPLE_RATE} to {MAX_SAMPLE_RATE} samples per second"),
    )
}

/// Whose egg-activation pattern and ciliary beat rate drive movement II.
/// Movements I, III and IV use human values in both cases: the dataset has no
/// mouse records for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Species {
    /// The human preset of egg-activation-models and the human oviduct's ciliary beat.
    #[default]
    Human,
    /// The mouse preset of egg-activation-models and the mouse oviduct's ciliary beat.
    Mouse,
}

impl Species {
    /// The preset's name in egg-activation-models: `"human"` or `"mouse"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Mouse => "mouse",
        }
    }
}

/// A measured calcium trace that replaces the model trace in movement II:
/// times in seconds and values normalised to [0, 1].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    /// The sample times in seconds, strictly increasing.
    pub t: Vec<f64>,
    /// The normalised values, each from 0 to 1.
    pub values: Vec<f64>,
}

impl Trace {
    /// A trace from CSV text with the time in the first column and the value
    /// in the second, read by egg-activation-models' `load_trace_csv`: the
    /// times are multiplied by `time_unit_s` (seconds per time unit), the
    /// values are normalised to [0, 1] as (v − min) / (max − min + 1e-12)
    /// (the smallest becomes 0; the largest becomes 1 or just under it when
    /// the values differ by far more than 1e-12, and less when they do not),
    /// and rows that hold no finite time and value (a header, a blank line)
    /// are skipped. A byte-order mark at the start of the text is dropped
    /// first: left in, it would make the first row's time unreadable, and a
    /// file without a header line would lose its first sample without a
    /// word. The result is checked as [`compose`](crate::compose) checks a
    /// trace.
    pub fn from_csv(text: &str, time_unit_s: f64) -> Result<Self> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let (t, values) = load_trace_csv(text, 0, 1, time_unit_s)?;
        let trace = Self { t, values };
        trace.check()?;
        Ok(trace)
    }

    /// The time from the first sample to the last, in seconds.
    pub(crate) fn span(&self) -> f64 {
        self.t
            .last()
            .zip(self.t.first())
            .map_or(0.0, |(b, a)| b - a)
    }

    /// Checks the trace: as many values as times, at least 2 and at most
    /// egg-activation-models' `MAX_SAMPLES` of them; finite times that strictly
    /// increase and span 1 s to `MAX_SAMPLES` s; values from 0 to 1.
    pub(crate) fn check(&self) -> Result<()> {
        let most = egg_activation_models::MAX_SAMPLES;
        let n = self.t.len();
        require(
            n == self.values.len() && (2..=most).contains(&n),
            "trace",
            self.values.len() as f64,
            &format!("as many values as times, from 2 to {most} of them"),
        )?;
        if let Some(bad) = self.t.iter().find(|t| !t.is_finite()) {
            return Err(GenesisError::new("trace", *bad, "finite in every time"));
        }
        if let Some(pair) = self.t.windows(2).find(|w| w[1] <= w[0]) {
            let requirement = "strictly increasing in time";
            return Err(GenesisError::new("trace", pair[1], requirement));
        }
        if let Some(bad) = self.values.iter().find(|v| !(0.0..=1.0).contains(*v)) {
            let requirement = "normalised: every value from 0 to 1";
            return Err(GenesisError::new("trace", *bad, requirement));
        }
        let span = self.span();
        require(
            (1.0..=(most - 1) as f64).contains(&span),
            "trace",
            span,
            &format!("from 1 s to {} s long", most - 1),
        )
        .map(drop)
    }
}

/// Everything that can be chosen about the piece. [`Default`] is the released
/// piece: human values, the model calcium trace, movements of 34, 120, 75 and
/// 70 s, seed 0 and 44 100 samples per second.
///
/// As JSON, an options object lists any of these fields and the missing ones
/// keep their defaults; unknown fields are an error, and `seed` and
/// `sample_rate` may be written as whole floats (`3.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// Whose egg-activation pattern and ciliary beat rate drive movement II.
    pub species: Species,
    /// A measured calcium trace for movement II, in place of the model's.
    /// Zinc sparks are then left out: they are a model output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Trace>,
    /// The length of movement I in seconds.
    pub approach_seconds: f64,
    /// The length of movement II in seconds; it sets the time compression of
    /// the hours of egg activation.
    pub activation_seconds: f64,
    /// The length of movement III in seconds.
    pub cleavage_seconds: f64,
    /// The length of movement IV in seconds.
    pub heart_seconds: f64,
    /// The seed of every random element. Each random stream adds its own
    /// constant to it (see [`Plan`](crate::Plan)).
    #[serde(deserialize_with = "seed")]
    pub seed: u32,
    /// Samples per second, from [`MIN_SAMPLE_RATE`] to [`MAX_SAMPLE_RATE`].
    #[serde(deserialize_with = "sample_rate")]
    pub sample_rate: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            species: Species::Human,
            trace: None,
            approach_seconds: 34.0,
            activation_seconds: 120.0,
            cleavage_seconds: 75.0,
            heart_seconds: 70.0,
            seed: 0,
            sample_rate: SR,
        }
    }
}

/// A whole number that fits a `u32`, written as an integer or as a whole float
/// and checked by egg-activation-models' `whole`, so that nothing is truncated
/// or wrapped. The error is `requirement`, which names the field and the range
/// the option accepts, and the number that was given.
fn whole_u32<'de, D: Deserializer<'de>>(
    d: D,
    requirement: &str,
) -> std::result::Result<u32, D::Error> {
    let x = f64::deserialize(d)?;
    whole("options", x).map_err(|_| serde::de::Error::custom(format!("{requirement}, got {x}")))
}

fn seed<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u32, D::Error> {
    let requirement = format!("seed must be a whole number from 0 to {}", u32::MAX);
    whole_u32(d, &requirement)
}

fn sample_rate<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u32, D::Error> {
    let requirement =
        format!("sample_rate must be a whole number from {MIN_SAMPLE_RATE} to {MAX_SAMPLE_RATE}");
    whole_u32(d, &requirement)
}

impl Options {
    /// The four movement lengths in order, each with its option's name.
    pub(crate) fn durations(&self) -> [(&'static str, f64); 4] {
        [
            ("approach_seconds", self.approach_seconds),
            ("activation_seconds", self.activation_seconds),
            ("cleavage_seconds", self.cleavage_seconds),
            ("heart_seconds", self.heart_seconds),
        ]
    }

    /// Checks the options: every movement from [`MIN_MOVEMENT_S`] to
    /// [`MAX_MOVEMENT_S`] seconds long; a sample rate from [`MIN_SAMPLE_RATE`]
    /// to [`MAX_SAMPLE_RATE`]; the whole piece (the movements, the 1.5 s gap
    /// after each and the 3 s reverb tail) at most signal-core's
    /// `MAX_SAMPLES / 2` stereo frames long; and the trace, if there is one
    /// (at least 2 samples, times strictly increasing over 1 s or more,
    /// values from 0 to 1). [`compose`](crate::compose) runs it first.
    pub fn check(&self) -> Result<()> {
        let mut total = REVERB_T60_S;
        for (name, seconds) in self.durations() {
            total += within(name, seconds, MIN_MOVEMENT_S, MAX_MOVEMENT_S)? + GAP_S;
        }
        let rate = rate_in_range(self.sample_rate)?;
        require(
            total * rate <= (MAX_SAMPLES / 2) as f64,
            "sample_rate",
            rate,
            &format!("low enough that the {total} s piece fits in MAX_SAMPLES / 2 stereo frames"),
        )?;
        self.trace.as_ref().map_or(Ok(()), Trace::check)
    }

    /// The options as a JSON object with every field (no `trace` if there is none).
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    /// Options from a JSON object; missing fields keep their defaults. The
    /// values are checked when [`compose`](crate::compose) uses them.
    pub fn from_json(text: &str) -> Result<Self> {
        from_object(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_keeps_defaults_and_reads_whole_floats() {
        let o = Options::from_json(r#"{"species": "mouse", "seed": 7.0, "sample_rate": 8000}"#)
            .unwrap();
        let want = Options {
            species: Species::Mouse,
            seed: 7,
            sample_rate: 8000,
            ..Options::default()
        };
        assert_eq!(o, want);
        assert_eq!(Options::from_json(&o.to_json().unwrap()).unwrap(), o);
        assert_eq!(Options::from_json("{}").unwrap(), Options::default());
        for bad in [
            r#"{"seed": 1.5}"#,
            r#"{"seed": -1}"#,
            r#"{"seed": 4294967296}"#,
            r#"{"sample_rate": 44100.5}"#,
            r#"{"species": "rabbit"}"#,
            r#"{"tempo": 1}"#,
            r#"{"trace": {"t": [0, 1]}}"#,
        ] {
            assert_eq!(Options::from_json(bad).unwrap_err().name(), "json", "{bad}");
        }
        // The message names the option and the range it accepts, not the reader's own limits.
        let message = |json: &str| Options::from_json(json).unwrap_err().to_string();
        assert_eq!(
            message(r#"{"seed": 1.5}"#),
            "seed must be a whole number from 0 to 4294967295, got 1.5"
        );
        assert_eq!(
            message(r#"{"seed": 4294967296}"#),
            "seed must be a whole number from 0 to 4294967295, got 4294967296"
        );
        assert_eq!(
            message(r#"{"sample_rate": 44100.5}"#),
            "sample_rate must be a whole number from 200 to 192000, got 44100.5"
        );
        assert!(message(r#"{"tempo": 1}"#).starts_with("unknown field `tempo`, expected one of"));
        assert!(message(r#"{"species": "rabbit"}"#).starts_with("unknown variant `rabbit`"));
        assert!(message("{").starts_with("invalid JSON: "));
    }

    #[test]
    fn options_are_checked_field_by_field() {
        assert!(Options::default().check().is_ok());
        let name = |change: fn(&mut Options)| {
            let mut o = Options::default();
            change(&mut o);
            o.check().unwrap_err().name()
        };
        assert_eq!(name(|o| o.approach_seconds = 5.9), "approach_seconds");
        assert_eq!(
            name(|o| o.activation_seconds = f64::NAN),
            "activation_seconds"
        );
        assert_eq!(name(|o| o.cleavage_seconds = 601.0), "cleavage_seconds");
        assert_eq!(name(|o| o.heart_seconds = -70.0), "heart_seconds");
        assert_eq!(name(|o| o.sample_rate = 199), "sample_rate");
        assert_eq!(name(|o| o.sample_rate = 192_001), "sample_rate");
        // Forty minutes at 192 kHz is more than MAX_SAMPLES / 2 frames.
        let long = |o: &mut Options| {
            o.approach_seconds = 600.0;
            o.activation_seconds = 600.0;
            o.cleavage_seconds = 600.0;
            o.heart_seconds = 600.0;
            o.sample_rate = 192_000;
        };
        assert_eq!(name(long), "sample_rate");
        // The limit itself: MAX_SAMPLES / 2 = 134,217,728 frames are 699.05 s
        // at 192 kHz, with 128 frames to spare; 0.01 s more is 1,792 too many.
        let at_the_limit = |activation_seconds: f64| Options {
            approach_seconds: 600.0,
            activation_seconds,
            cleavage_seconds: 6.0,
            heart_seconds: 6.0,
            sample_rate: 192_000,
            ..Options::default()
        };
        assert_eq!(MAX_SAMPLES / 2, 134_217_728);
        assert!(at_the_limit(78.05).check().is_ok());
        let e = at_the_limit(78.06).check().unwrap_err();
        assert_eq!((e.name(), e.value()), ("sample_rate", 192_000.0));
    }

    #[test]
    fn traces_are_checked() {
        let trace = |t: &[f64], values: &[f64]| Trace {
            t: t.to_vec(),
            values: values.to_vec(),
        };
        assert!(trace(&[0.0, 30.0, 60.0], &[0.0, 1.0, 0.2]).check().is_ok());
        for bad in [
            trace(&[0.0], &[0.5]),
            trace(&[0.0, 1.0, 2.0], &[0.5, 0.5]),
            trace(&[0.0, f64::INFINITY], &[0.5, 0.5]),
            trace(&[0.0, 5.0, 5.0], &[0.1, 0.2, 0.3]),
            trace(&[0.0, 5.0], &[0.1, 1.5]),
            trace(&[0.0, 5.0], &[f64::NAN, 0.5]),
            trace(&[0.0, 0.5], &[0.1, 0.5]),
        ] {
            assert_eq!(bad.check().unwrap_err().name(), "trace", "{bad:?}");
            let options = Options {
                trace: Some(bad),
                ..Options::default()
            };
            assert_eq!(options.check().unwrap_err().name(), "trace");
        }
        let csv = "time_min,ratio\n0,1.0\n1,3.0\n2,2.0\n";
        let read = Trace::from_csv(csv, 60.0).unwrap();
        assert_eq!(read.t, [0.0, 60.0, 120.0]);
        assert_eq!(read.values[0], 0.0);
        assert!(read.values[1] < 1.0 && read.values[1] > 0.999_999);
        // The largest value becomes 1 only when the values differ by far more
        // than the 1e-12 that is added to their range: with 16-bit counts it
        // is 1, and with values 1e-12 apart it is one half.
        let largest = |csv: &str| Trace::from_csv(csv, 1.0).unwrap().values[1];
        assert_eq!(largest("0,0\n1,65535\n"), 1.0);
        assert_eq!(largest("0,0\n1,1e-12\n"), 0.5);
        // A byte-order mark does not cost a file without a header its first sample.
        let marked = Trace::from_csv("\u{feff}0,1.0\n1,3.0\n2,2.0\n", 60.0).unwrap();
        assert_eq!(marked, read);
        assert_eq!(Trace::from_csv("t,v\n", 1.0).unwrap_err().name(), "text");
        assert_eq!(Trace::from_csv("0,1\n", 1.0).unwrap_err().name(), "trace");
        assert_eq!(Trace::from_csv(csv, 0.0).unwrap_err().name(), "time_unit_s");
    }
}
