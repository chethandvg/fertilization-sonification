// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! # Genesis: fertilization sonification
//!
//! A four-movement piece driven by measured and modelled values from fertilisation to the embryo's heartbeat, built on proved maths and tested code, and playable in the browser.
//!
//! Part of [Frequencies of Life](https://chethandvg.github.io/frequencies-of-life/). Each public function corresponds to
//! claims in `claims.yaml`; the README lists what is proved and how.
//!
//! Nothing here is a recording: fertilisation makes no sound we could hear.
//! Every sound is documented: most translate a measured or modelled rhythm
//! into sound, and those that carry no data (a swell, hour ticks, the random
//! notes of a chime burst, a second heartbeat, a noise bed and a held chord)
//! are labelled as such. The piece has four movements: I Approach (sperm
//! flagellar beats), II Activation (a model of the egg's calcium
//! oscillations, zinc sparks and CaMKII activity), III Cleavage (the cell
//! count climbs the harmonic series) and IV Heart (the embryonic heart rate,
//! played at its real tempo).
//!
//! The crate has two steps, so that the score exists before any audio does.
//!
//! * **Composing** is pure data. [`compose`] turns [`Options`] into a
//!   [`Piece`]: the discrete notes as data series for sonification-core (one
//!   event per point of a series, each with the series' claim id), the
//!   continuous layers and the master chain as a [`Plan`] (the piece's render
//!   settings), and the score as [`ScoreRow`]s.
//! * **Rendering** is audio. [`render`] plays the notes with
//!   sonification-core, which writes their manifest and an events-only WAV
//!   file (the stem), adds the continuous layers, and runs the master chain
//!   (movement fades, reverb, fade, loudness normalisation) to the full mix.
//!   The [`Record`] it returns ties the three together: the plan, the
//!   manifest's SHA-256 and the SHA-256 of both WAV files. [`mix`] gives the
//!   full mix as samples, without the files.
//!
//! [`rebuild`] renders the full mix again from a record and its manifest, and
//! [`check`] compares all four artefacts with each other and with what
//! [`compose`] gives for the record's options.
//!
//! ```
//! use fertilization_sonification::{Options, check, compose, render, score_csv};
//!
//! // The default piece: human values, 44.1 kHz, about five minutes.
//! let piece = compose(&Options::default())?;
//! assert_eq!(piece.plan.movements[1].name, "II Activation");
//! assert_eq!(piece.plan.movements[1].start_s, 35.5); // after 34 s and a 1.5 s gap
//! assert!(score_csv(&piece.score).starts_with("movement,biological event,"));
//!
//! // A short, low-rate version renders in well under a second.
//! let short = Options {
//!     approach_seconds: 6.0,
//!     activation_seconds: 6.0,
//!     cleavage_seconds: 6.0,
//!     heart_seconds: 6.0,
//!     sample_rate: 2000,
//!     ..Options::default()
//! };
//! let out = render(&compose(&short)?)?;
//! assert_eq!(out.record.stem_sha256, out.manifest.audio.sha256);
//! assert_eq!(out.wav.len() as u64, 44 + 4 * out.record.audio.frames);
//! // The four artefacts belong together, byte for byte.
//! assert!(check(&out.record, &out.manifest_json, &out.stem_wav, &out.wav)?.pass);
//! # Ok::<(), fertilization_sonification::GenesisError>(())
//! ```
//!
//! Invalid input is a [`GenesisError`], never a panic: a movement shorter than
//! [`MIN_MOVEMENT_S`] or longer than [`MAX_MOVEMENT_S`], a sample rate outside
//! [`MIN_SAMPLE_RATE`]..=[`MAX_SAMPLE_RATE`], a piece too long for its sample
//! rate, a calcium trace that is not increasing in time or not normalised, a
//! record whose plan cannot be played. Errors raised by the libraries
//! underneath keep the name of the argument they are about.

use std::fmt;

mod compose;
mod curve;
mod data;
mod mix;
mod options;
mod plan;
mod record;
mod score;

pub use compose::{CREATOR, LICENCE, Piece, compose};
pub use egg_activation_models::EggActivationParams;
pub use mix::{Rendered, mix, rebuild, render};
pub use options::{
    MAX_MOVEMENT_S, MAX_SAMPLE_RATE, MIN_MOVEMENT_S, MIN_SAMPLE_RATE, Options, Species, Trace,
};
pub use plan::{Activation, Layer, Master, Movement, Plan, Sound, Switch};
pub use record::{
    Audio, Check, LayerCheck, MIN_ONSET_GAP_S, RECORD_SCHEMA, Record, Software, check,
    manifest_from_json,
};
pub use score::{SCORE_HEADER, ScoreRow, score_csv, score_from_json};
pub use sonification_core::{Event, Manifest, ManifestInfo, Series, Source, Verification};

/// An option, argument or record field outside the range a function accepts,
/// or JSON that does not describe the expected value.
#[derive(Debug, Clone)]
pub struct GenesisError {
    name: &'static str,
    value: f64,
    message: String,
}

/// Two errors are equal when they name the same thing with the same message
/// and the same value. The values are compared as bits, so an error whose
/// value is NaN (its value was text, or not a number) equals its own copy.
impl PartialEq for GenesisError {
    fn eq(&self, other: &Self) -> bool {
        (self.name, &self.message, self.value.to_bits())
            == (other.name, &other.message, other.value.to_bits())
    }
}

impl GenesisError {
    fn new(name: &'static str, value: f64, requirement: &str) -> Self {
        Self {
            name,
            value,
            message: format!("{name} must be {requirement}, got {value}"),
        }
    }

    /// An error whose offending value is text, not a number (its `value` is NaN).
    fn text(name: &'static str, requirement: &str, got: &str) -> Self {
        Self {
            name,
            value: f64::NAN,
            message: format!("{name} must be {requirement}, got {got:?}"),
        }
    }

    /// The option, argument or field that was out of range (`"json"` for JSON
    /// that cannot be read as the expected value, `"params"` for egg-model
    /// parameters that cannot be read).
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The offending value (for a length or a count, the number as an `f64`;
    /// NaN when the value is text).
    pub fn value(&self) -> f64 {
        self.value
    }
}

impl fmt::Display for GenesisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GenesisError {}

/// Errors of the libraries underneath keep their parameter name, value and message.
macro_rules! upstream {
    ($($t:ty),*) => {$(
        impl From<$t> for GenesisError {
            fn from(e: $t) -> Self {
                Self { name: e.name(), value: e.value(), message: e.to_string() }
            }
        }
    )*};
}

upstream!(
    sonification_core::SonifyError,
    signal_core::SignalError,
    synthesis_theory::SynthError,
    audio_safety_math::SafetyError,
    pitch_math::PitchError,
    rhythm_units::RhythmError
);

impl From<egg_activation_models::EggError> for GenesisError {
    fn from(e: egg_activation_models::EggError) -> Self {
        use egg_activation_models::EggError;
        let message = e.to_string();
        let (name, value) = match e {
            EggError::Invalid { name, value, .. } => (name, value),
            EggError::Message(_) => ("params", f64::NAN),
        };
        Self {
            name,
            value,
            message,
        }
    }
}

impl From<biological_rhythms_dataset::Error> for GenesisError {
    fn from(e: biological_rhythms_dataset::Error) -> Self {
        use biological_rhythms_dataset::Error;
        let message = e.to_string();
        let (name, value) = match e {
            Error::OutOfRange { name, value, .. } => (name, value),
            Error::Units(e) => (e.name(), e.value()),
            _ => ("claim", f64::NAN),
        };
        Self {
            name,
            value,
            message,
        }
    }
}

/// Text that is not JSON at all is reported as `invalid JSON: …`. JSON that is
/// well formed but is not the expected value (an unknown or a missing field, a
/// value of the wrong type, a whole number out of range) is reported in the
/// reader's own words, such as ``unknown field `tempo`, expected one of …``.
impl From<serde_json::Error> for GenesisError {
    fn from(e: serde_json::Error) -> Self {
        let message = if e.is_data() {
            e.to_string()
        } else {
            format!("invalid JSON: {e}")
        };
        Self {
            name: "json",
            value: f64::NAN,
            message,
        }
    }
}

/// The result type of this crate.
pub type Result<T> = std::result::Result<T, GenesisError>;

fn require(ok: bool, name: &'static str, value: f64, requirement: &str) -> Result<f64> {
    if ok {
        Ok(value)
    } else {
        Err(GenesisError::new(name, value, requirement))
    }
}

/// What kind of JSON value `value` is, in words, for an error message.
fn kind(value: &serde_json::Value) -> &'static str {
    use serde_json::Value;
    match value {
        Value::Object(_) => "an object",
        Value::Array(_) => "an array",
        Value::String(_) => "text",
        Value::Number(_) => "a number",
        Value::Bool(_) => "true or false",
        Value::Null => "null",
    }
}

/// Reads `T` from a JSON object. Anything else (an array, which serde would
/// otherwise read as a struct's fields in order, a number, text) is an error.
fn object<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T> {
    if value.is_object() {
        Ok(serde_json::from_value(value)?)
    } else {
        Err(GenesisError::text("json", "a JSON object", kind(&value)))
    }
}

/// Reads `T` from the text of a JSON object (see [`object`]).
fn from_object<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    object(serde_json::from_str(text)?)
}

/// `value` when it is a number in `[min, max]` (so NaN is rejected too).
fn within(name: &'static str, value: f64, min: f64, max: f64) -> Result<f64> {
    require(
        (min..=max).contains(&value),
        name,
        value,
        &format!("a number from {min} to {max}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_name_the_argument_and_keep_upstream_messages() {
        let e = within("heart_seconds", 2.0, 6.0, 600.0).unwrap_err();
        assert_eq!((e.name(), e.value()), ("heart_seconds", 2.0));
        assert_eq!(
            e.to_string(),
            "heart_seconds must be a number from 6 to 600, got 2"
        );
        assert!(within("x", f64::NAN, 0.0, 1.0).is_err());
        let e: GenesisError = signal_core::n_samples(-1.0, 8000).unwrap_err().into();
        assert_eq!((e.name(), e.value()), ("dur", -1.0));
        let e: GenesisError = EggActivationParams::preset("rabbit").unwrap_err().into();
        assert_eq!(e.name(), "params");
        assert!(e.value().is_nan() && e.to_string().contains("rabbit"));
        let e: GenesisError = biological_rhythms_dataset::get("bio:NOTHING")
            .unwrap_err()
            .into();
        assert_eq!(e.name(), "claim");
        let e: GenesisError = biological_rhythms_dataset::heart_rate_at(1.0)
            .unwrap_err()
            .into();
        assert_eq!((e.name(), e.value()), ("weeks", 1.0));
        let e: GenesisError = serde_json::from_str::<f64>("x").unwrap_err().into();
        assert_eq!(e.name(), "json");
        assert!(e.to_string().starts_with("invalid JSON: "), "{e}");
        // Well-formed JSON of the wrong shape is reported in the reader's own words.
        let e = from_object::<Options>(r#"{"tempo": 1}"#).unwrap_err();
        assert_eq!(e.name(), "json");
        assert!(e.to_string().starts_with("unknown field `tempo`"), "{e}");
        let e = from_object::<Options>(r#"{"heart_seconds": "70"}"#).unwrap_err();
        assert!(e.to_string().starts_with("invalid type: string"), "{e}");
        let e = from_object::<Options>("[]").unwrap_err();
        assert_eq!(
            e.to_string(),
            "json must be a JSON object, got \"an array\""
        );
        assert_eq!(from_object::<Options>("{}").unwrap(), Options::default());
        assert_eq!(from_object::<Options>("{").unwrap_err().name(), "json");
        let e = GenesisError::text("schema", "genesis-piece/0.1", "other");
        assert_eq!(
            e.to_string(),
            "schema must be genesis-piece/0.1, got \"other\""
        );
        // An error equals its own copy, also when its value is NaN.
        assert!(e.value().is_nan() && e == e.clone());
        assert_ne!(e, GenesisError::text("schema", "genesis-piece/0.1", "x"));
        assert_ne!(
            GenesisError::new("seed", 1.0, "whole"),
            GenesisError::new("seed", 2.0, "whole")
        );
    }
}
