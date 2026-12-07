// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The piece's record, which ties the full mix to the manifest of its notes,
//! and the check of all four artefacts against each other and against the
//! record's options.

use crate::compose::{Piece, compose};
use crate::mix::rebuild_mix;
use crate::options::Options;
use crate::plan::Plan;
use crate::{GenesisError, Result, from_object};
use audio_safety_math::{peak_dbfs, rms_dbfs};
use serde::{Deserialize, Serialize};
use sonification_core::{
    DEFAULT_TOLERANCE_S, Manifest, OnsetParams, Verification, render, sha256_hex, verify,
    verify_wav,
};

/// The format of the records this crate writes.
pub const RECORD_SCHEMA: &str = "genesis-piece/0.1";

/// The software that rendered a piece.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Software {
    /// The package name, `fertilization-sonification`.
    pub name: String,
    /// Its version.
    pub version: String,
}

/// The full mix as a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audio {
    /// `wav-pcm16`: a 16-bit PCM WAV file as signal-core's `write_wav` writes it.
    pub encoding: String,
    /// Channels per frame, 2.
    pub channels: u32,
    /// Frames (samples per channel).
    pub frames: u64,
    /// The peak level of the mix before it was written, in dBFS.
    pub peak_dbfs: f64,
    /// The RMS level of the mix before it was written, over both channels, in dBFS.
    pub rms_dbfs: f64,
    /// The SHA-256 of the whole WAV file, header included, in lowercase hexadecimal.
    pub sha256: String,
}

impl Audio {
    /// The audio block of the full mix `full`, written as the WAV file `wav`
    /// in the encoding and the channels of `manifest`'s events stem.
    fn of(manifest: &Manifest, full: &[f64], wav: &[u8]) -> Result<Self> {
        Ok(Self {
            encoding: manifest.audio.encoding.clone(),
            channels: manifest.audio.channels,
            frames: (full.len() / 2) as u64,
            peak_dbfs: peak_dbfs(full)?,
            rms_dbfs: rms_dbfs(full)?,
            sha256: sha256_hex(wav),
        })
    }
}

/// The record of a rendered piece (`genesis-piece/0.1`): the render settings
/// that the sonification manifest does not hold, and the hashes that tie the
/// full mix to the manifest of its notes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// [`RECORD_SCHEMA`].
    pub schema: String,
    /// The piece's title.
    pub title: String,
    /// Who made it.
    pub creator: String,
    /// The licence of the audio, score, manifest and this record (an SPDX identifier).
    pub licence: String,
    /// The software that rendered the piece. It says which version wrote the
    /// record; [`check`] does not compare it with the version that checks.
    pub software: Software,
    /// The options the piece was composed from. [`check`] composes them again
    /// and compares (its `composed`).
    pub options: Options,
    /// The render settings: the movements, the continuous layers and the master chain.
    pub plan: Plan,
    /// The SHA-256 of the manifest's JSON text, as `Manifest::to_json` writes it.
    pub manifest_sha256: String,
    /// The SHA-256 of the events-only WAV file, which the manifest records too.
    pub stem_sha256: String,
    /// The full mix as a file.
    pub audio: Audio,
}

impl Record {
    /// The record of `piece`, rendered to `manifest` (whose JSON text is
    /// `manifest_json`) and the full mix `full`, written as the WAV file `wav`.
    pub(crate) fn new(
        piece: &Piece,
        manifest: &Manifest,
        manifest_json: &str,
        full: &[f64],
        wav: &[u8],
    ) -> Result<Self> {
        Ok(Self {
            schema: RECORD_SCHEMA.to_owned(),
            title: piece.info.title.clone(),
            creator: piece.info.creator.clone(),
            licence: piece.info.licence.clone(),
            software: Software {
                name: env!("CARGO_PKG_NAME").to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            options: piece.options.clone(),
            plan: piece.plan.clone(),
            manifest_sha256: sha256_hex(manifest_json.as_bytes()),
            stem_sha256: manifest.audio.sha256.clone(),
            audio: Audio::of(manifest, full, wav)?,
        })
    }

    /// The record as pretty-printed JSON (two-space indent). Numbers are
    /// written in their shortest exact form, so [`from_json`](Self::from_json)
    /// gives back the same record.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Reads a record from JSON; its `schema` must be [`RECORD_SCHEMA`].
    pub fn from_json(text: &str) -> Result<Self> {
        let record: Self = from_object(text)?;
        if record.schema != RECORD_SCHEMA {
            return Err(GenesisError::text("schema", RECORD_SCHEMA, &record.schema));
        }
        Ok(record)
    }
}

/// Reads a sonification manifest from the text of a JSON object, with
/// sonification-core's `Manifest::from_json`, which checks its `schema`. An
/// array of the fields' values in order, which that reader would take for a
/// manifest, is an error here, as it is for this crate's own types.
pub fn manifest_from_json(text: &str) -> Result<Manifest> {
    from_object::<serde::de::IgnoredAny>(text)?;
    Ok(Manifest::from_json(text)?)
}

/// The smallest time between two onsets that [`check`] tells apart, in
/// seconds: 30 ms, where sonification-core's default is 50 ms. The embryo's
/// dub starts 0.3 s after its lub whatever the tempo, so at the fastest heart
/// rates of movement IV the next lub follows that dub by little more than
/// 40 ms.
pub const MIN_ONSET_GAP_S: f64 = 0.03;

/// How many of one layer's notes the onset detector found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerCheck {
    /// The layer's name.
    pub name: String,
    /// The number of its events.
    pub events: usize,
    /// How many of them were matched to an onset of the events stem, where
    /// every layer sounds.
    pub matched: usize,
    /// How many were matched when the layer's events were rendered alone.
    pub matched_alone: usize,
    /// Whether the layer passes the onset round trip alone: every event
    /// matched and no onset left over.
    pub passes_alone: bool,
}

/// The result of [`check`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// Whether the manifest is the one the record names: its text has the
    /// record's `manifest_sha256`, it records the record's `stem_sha256`, and
    /// its title, creator and licence are the record's.
    pub manifest_matches: bool,
    /// Whether the record and the manifest are what this build's
    /// [`compose`] gives for the record's options: the plan (every movement,
    /// continuous layer and master setting, with the layers' names and claim
    /// ids), the title, creator and licence, the manifest's sources (claim
    /// ids, DOIs and values), and every layer of notes (its name, claim,
    /// mapping and events). False for options that cannot be composed, and
    /// for a piece that was changed by hand after it was composed.
    pub composed: bool,
    /// sonification-core's `verify_wav` of the events stem against the
    /// manifest, with its default tolerance (2 ms) and onset settings but
    /// [`MIN_ONSET_GAP_S`] between onsets, and a step of one sample where the
    /// default step of 1 ms is shorter (at every rate below 1 kHz; there the
    /// detector is too coarse for the tolerance and finds little, and below
    /// 501 Hz sonification-core refuses the default step, which rounds to no
    /// sample at all). Its `wav_reproduces` says whether
    /// the manifest's events render to exactly the stem; its `matched`,
    /// `missing` and `extra` say what the onset detector found, and its own
    /// `pass` asks for every onset.
    pub stem: Verification,
    /// The onset matches layer by layer: in the stem, and with each layer's
    /// events rendered alone.
    pub layers: Vec<LayerCheck>,
    /// Whether the full mix is the file the record describes: the record's
    /// settings and the manifest's events render to the same bytes
    /// ([`rebuild`](crate::rebuild)), and the record's `audio` block (its
    /// encoding, channels, frame count, peak and RMS levels and SHA-256) is
    /// that render's.
    pub mix_reproduces: bool,
    /// True when the manifest matches, the record and the manifest are what
    /// the record's options compose, the manifest describes its own events
    /// (`stem.events_reproduce`), the stem has the manifest's length and
    /// reproduces byte for byte, and the full mix reproduces. The onset
    /// matches take no part: notes that sound together cannot all be told
    /// apart by an onset detector, and the README says which can.
    pub pass: bool,
}

/// Whether `piece`, composed from the record's options, is what `record` and
/// `manifest` hold.
fn composes(piece: &Piece, record: &Record, manifest: &Manifest) -> bool {
    let info = &piece.info;
    let named = (&info.title, &info.creator, &info.licence);
    piece.plan == record.plan
        && named == (&record.title, &record.creator, &record.licence)
        && named == (&manifest.title, &manifest.creator, &manifest.licence)
        && info.sources == manifest.sources
        && manifest.layers.len() == piece.series.len()
        && manifest
            .layers
            .iter()
            .zip(&piece.series)
            .all(|(l, s)| (&l.name, &l.claim, &l.mapping) == (&s.name, &s.claim, &s.mapping))
        && piece
            .events()
            .is_ok_and(|events| manifest.events().eq(&events))
}

/// Checks the four artefacts of a rendered piece against each other and
/// against the record's options: the record, the manifest's JSON text, the
/// events stem and the full mix.
///
/// A pass ties the full mix, byte for byte, to the record's render settings
/// and to every event of the manifest (its data point, claim, time, pitch,
/// gain, pan, length and instrument), the record's audio block to that mix,
/// the manifest to the record, and all of them to the record's options:
/// composing those options again gives the record's plan and the manifest's
/// sources, layers and events. It holds on the build that rendered the piece;
/// on another build the last bits of a number can differ, and with them a
/// byte of a WAV file. Two things it does not check. The record's `software`
/// block is not compared with the version that checks: if another version
/// composes or renders differently, the other comparisons fail. And whether
/// the sources' DOIs and values are right is not something a check of files
/// can show: a pass says that they are the ones this crate writes for those
/// options.
///
/// A piece that was changed by hand after it was composed (another gain,
/// another note) does not pass, because its options no longer describe it;
/// `manifest_matches`, `stem` and `mix_reproduces` still say whether its
/// files belong together.
///
/// The report also says how far the notes' timing can be recovered from the
/// sound alone: which events sonification-core's onset detector finds in the
/// stem, and which it finds when each layer is rendered on its own.
///
/// `manifest_json` is the manifest's text exactly as it was written
/// ([`Rendered::manifest_json`](crate::Rendered), the tool's
/// `genesis_manifest.json`): the record holds the SHA-256 of that text, so the
/// same manifest written with other spacing or line endings does not match.
/// `stem_wav` must be a stereo 16-bit PCM WAV file at the manifest's sample
/// rate. The score is not an argument: it is `compose(&record.options)?.score`,
/// which the `genesis` tool compares with its score file. The cost is about
/// three renders of the notes and one of the full mix.
///
/// Files that cannot be checked are an error, not a report, and nothing is
/// rendered for them: a manifest that is not JSON of the right schema, a stem
/// that is not a WAV file, a record whose sample rate, movements, gap or
/// reverb decay give the piece no length, a manifest whose sample rate is not
/// that of the record's plan (whichever of the two is the higher), and a
/// manifest with a note that would end after the record's piece. Without the
/// last two rules a manifest that does not belong to the record could make
/// the check render notes of any length. A plan with a setting that cannot
/// be used (a peak ceiling above 0 dBFS, say) is not among them: the check
/// reports that the full mix does not reproduce.
pub fn check(record: &Record, manifest_json: &str, stem_wav: &[u8], wav: &[u8]) -> Result<Check> {
    let manifest = manifest_from_json(manifest_json)?;
    let settings = manifest.settings();
    record.plan.rendered_at(settings.sample_rate)?;
    record.plan.frames_holding(manifest.events())?;
    let manifest_matches = sha256_hex(manifest_json.as_bytes()) == record.manifest_sha256
        && manifest.audio.sha256 == record.stem_sha256
        && (&manifest.title, &manifest.creator, &manifest.licence)
            == (&record.title, &record.creator, &record.licence);
    let composed = compose(&record.options).is_ok_and(|piece| composes(&piece, record, &manifest));
    let default = OnsetParams::default();
    let params = OnsetParams {
        // The detector's step is one sample where the default 1 ms is shorter
        // (below 1 kHz); below 501 samples per second the default rounds to no
        // sample at all, which sonification-core refuses.
        hop_s: default
            .hop_s
            .max(1.0 / f64::from(settings.sample_rate.max(1))),
        min_gap_s: MIN_ONSET_GAP_S,
        ..default
    };
    let stem = verify_wav(&manifest, stem_wav, DEFAULT_TOLERANCE_S, &params)?;
    let mut layers = Vec::with_capacity(manifest.layers.len());
    for (i, layer) in manifest.layers.iter().enumerate() {
        // The layer alone: only the matching of its onsets is read from the report.
        let mut alone = manifest.clone();
        alone.layers = vec![layer.clone()];
        let notes = render(&layer.events, &settings)?;
        let found = verify(&alone, &notes, DEFAULT_TOLERANCE_S, &params)?;
        layers.push(LayerCheck {
            name: layer.name.clone(),
            events: layer.events.len(),
            matched: stem.matched.iter().filter(|m| m.layer == i).count(),
            matched_alone: found.matched.len(),
            passes_alone: found.missing.is_empty() && found.extra.is_empty(),
        });
    }
    let mix_reproduces = rebuild_mix(record, &manifest).is_ok_and(|(full, again)| {
        again == wav && Audio::of(&manifest, &full, &again).is_ok_and(|a| a == record.audio)
    });
    Ok(Check {
        pass: manifest_matches
            && composed
            && stem.events_reproduce
            && stem.frames_match
            && stem.wav_reproduces == Some(true)
            && mix_reproduces,
        manifest_matches,
        composed,
        stem,
        layers,
        mix_reproduces,
    })
}
