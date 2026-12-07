// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Composing: from options to the piece as data. No audio is made here.

use crate::curve::curves;
use crate::data::{claim, heart_rate_weeks};
use crate::options::{Options, Species};
use crate::plan::{Activation, GAP_S, Layer, Master, Movement, Plan, REVERB_T60_S, Sound, Switch};
use crate::score::ScoreRow;
use crate::{GenesisError, Result, from_object};
use audio_safety_math::amplitude_to_db;
use biological_rhythms_dataset as bio;
use egg_activation_models::{EggActivationParams, SpermParams, activation_events, zinc_sparks};
use pitch_math::{harmonic, midi_to_hz, nearest_note, octave_transpose};
use rhythm_units::{hz_from_bpm, period_from_hz};
use serde::{Deserialize, Serialize};
use signal_core::{SplitMix64, n_samples};
use sonification_core::{
    Event, Instrument, ManifestInfo, Mapping, ParamMap, PitchMap, Scale, Series, Source, TimeMap,
    sonify,
};

/// The creator named in the manifest and the record.
pub const CREATOR: &str = "Chethan Dandebala Venkatarama";

/// The licence of the music, audio, score and manifest, as an SPDX identifier.
pub const LICENCE: &str = "CC-BY-4.0";

/// The movements' names, in order.
const NAMES: [&str; 4] = ["I Approach", "II Activation", "III Cleavage", "IV Heart"];

/// The length of each movement's closing fade, in seconds (movement I has none).
const FADES_S: [f64; 4] = [0.0, 8.0, 6.0, 10.0];

/// What follows a value in the score's "real value / time" column when it is
/// not a measurement: an output of egg-activation-models, an assumption of the
/// piece, a random draw, or the dataset's interpolation between two measured
/// medians. The CSV has no column for a claim or its level, so the text itself
/// says it. A row without a mark holds the value of a dataset record, a value
/// read from the user's own calcium trace (a spike time, or the trace's
/// length), or a point of a time scale itself (time 0, a full hour).
const MODEL: &str = " (model)";
const ASSUMED: &str = " (assumed)";
const DRAWN: &str = " (drawn)";
const INTERPOLATED: &str = " (interpolated)";

/// The hours movement III runs on after the expanded blastocyst: an assumption
/// of the piece (`genesis:CLEAVAGE-TIMELINE`).
const PAST_EXPANDED_H: f64 = 4.0;

/// The constants the piece's random streams add to its seed, besides those of
/// egg-activation-models' presets (5 for the sperm voices, 11 for the egg).
const SEED_DITHER: u64 = 3;
const SEED_REVERB: u64 = 7;
const SEED_BREATH: u64 = 21;
const SEED_WHOOSH: u64 = 33;

/// The piece as data: everything [`render`](crate::render) needs, and the score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// The options the piece was composed from.
    pub options: Options,
    /// The manifest's title, creator, licence and data sources.
    pub info: ManifestInfo,
    /// The discrete notes, as data series for sonification-core: each series
    /// becomes a layer of the manifest, one event per point. A series' claim
    /// says how its points are known; the points of a zinc spark's chime burst
    /// (`genesis:ZINC-BURST`) and of the hour ticks (`genesis:HOUR-MARKERS`)
    /// are not data. A heartbeat's point is its time in the movement and its
    /// gestational age by the piece's sweep (`genesis:HEART-AGE-SWEEP`); with
    /// a measured calcium trace, a spike's point is read from the trace by
    /// the rule of `genesis:MEASURED-TRACE`.
    pub series: Vec<Series>,
    /// The render settings: the movements, the continuous layers and the master chain.
    pub plan: Plan,
    /// The score, one row per mapped biological event.
    pub score: Vec<ScoreRow>,
}

impl Piece {
    /// Every note of the piece, in the order sonification-core renders them:
    /// each series through its mapping (`sonify`), one after another.
    pub fn events(&self) -> Result<Vec<Event>> {
        let mut events = Vec::new();
        for s in &self.series {
            events.extend(sonify(&s.mapping, &s.times, &s.values, s.claim.as_deref())?);
        }
        Ok(events)
    }

    /// The piece as pretty-printed JSON.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Reads a piece from JSON. Its parts are checked when it is rendered.
    pub fn from_json(text: &str) -> Result<Self> {
        from_object(text)
    }
}

/// The piece under construction.
struct Builder {
    seed: u64,
    movements: Vec<Movement>,
    sources: Vec<Source>,
    series: Vec<Series>,
    layers: Vec<Layer>,
    score: Vec<ScoreRow>,
}

fn owned(claims: &[&str]) -> Vec<String> {
    claims.iter().map(|&c| c.to_owned()).collect()
}

impl Builder {
    /// Where movement `m` starts, and how long it is, in seconds.
    fn span(&self, m: usize) -> (f64, f64) {
        (self.movements[m].start_s, self.movements[m].duration_s)
    }

    /// Adds `claim` to the manifest's sources, unless it is there already.
    fn cite(&mut self, claim: &str, doi: Option<String>, values: &[f64]) {
        if !self.sources.iter().any(|s| s.claim == claim) {
            self.sources.push(Source {
                claim: claim.to_owned(),
                doi,
                values: values.to_vec(),
            });
        }
    }

    /// The value of the dataset record `id`, cited with its first source's DOI.
    fn measured(&mut self, id: &str) -> Result<f64> {
        let record = bio::get(id)?;
        let value = record.value.ok_or_else(|| {
            GenesisError::text("claim", "a dataset record with a single value", id)
        })?;
        let doi = record.sources.first().and_then(|s| s.doi.clone());
        self.cite(id, doi, &[value]);
        Ok(value)
    }

    /// A score row for movement `m`, `at_s` seconds after its start.
    fn row(
        &mut self,
        m: usize,
        event: &str,
        real: String,
        at_s: f64,
        mapping: String,
        claims: &[&str],
    ) {
        for c in claims {
            self.cite(c, None, &[]);
        }
        self.score.push(ScoreRow {
            movement: self.movements[m].name.clone(),
            event: event.to_owned(),
            real,
            audio_s: self.movements[m].start_s + at_s,
            mapping,
            claims: owned(claims),
        });
    }

    /// A continuous layer of movement `m`.
    fn layer(&mut self, m: usize, name: &str, claims: &[&str], gain: f64, pan: f64, sound: Sound) {
        for c in claims {
            self.cite(c, None, &[]);
        }
        self.layers.push(Layer {
            name: name.to_owned(),
            movement: m,
            claims: owned(claims),
            gain,
            pan,
            sound,
        });
    }

    /// A layer of discrete notes: the data points `(real time, value)` through
    /// `mapping`. A layer without points is left out.
    fn notes(&mut self, name: &str, mapping: Mapping, points: &[(f64, f64)], claim: Option<&str>) {
        if points.is_empty() {
            return;
        }
        if let Some(c) = claim {
            self.cite(c, None, &[]);
        }
        self.series.push(Series {
            name: name.to_owned(),
            mapping,
            times: points.iter().map(|p| p.0).collect(),
            values: points.iter().map(|p| p.1).collect(),
            claim: claim.map(str::to_owned),
        });
    }
}

fn constant(value: f64) -> ParamMap {
    ParamMap::Constant { value }
}

/// A linear map from `[x_lo, x_hi]` to `[out_lo, out_hi]`, held at its ends.
fn clamped(x_lo: f64, x_hi: f64, out_lo: f64, out_hi: f64) -> ParamMap {
    ParamMap::Linear {
        x_lo,
        x_hi,
        out_lo,
        out_hi,
        clamp: true,
    }
}

/// The pitch of MIDI note `note`, for every value.
fn midi(note: f64) -> PitchMap {
    PitchMap::Midi {
        map: constant(note),
        scale: None,
    }
}

/// The gain in dB of the linear amplitude `amp`, the same for every value.
fn level(amp: f64) -> Result<ParamMap> {
    Ok(constant(amplitude_to_db(amp)?))
}

/// The nearest note to `hz` and how far `hz` is from it, such as `G3 -22c`.
fn note(hz: f64) -> Result<String> {
    let (_, name, cents) = nearest_note(hz)?;
    Ok(format!("{name} {:+}c", cents.round() as i64))
}

/// A time-compression factor as the score writes it: a whole number from 10
/// up, and below 10 one more decimal for each power of ten (8.3, 0.42, 0.042),
/// so that the factor of a short calcium trace is not rounded to 0.
fn factor(x: f64) -> String {
    let decimals = [10.0, 1.0, 0.1, 0.01]
        .iter()
        .filter(|&&limit| x < limit)
        .count();
    format!("{x:.decimals$}")
}

/// Movement I: a chorus of sperm voices, each fluttering at its beat rate.
fn approach(b: &mut Builder) -> Result<()> {
    const M: usize = 0;
    let (_, d) = b.span(M);
    let sperm = SpermParams::default();
    let slowest = b.measured(claim::SPERM_VISCOUS)?;
    let fastest = b.measured(claim::SPERM_DILUTED)?;
    let hyperactivated = b.measured(claim::SPERM_HYPERACTIVATED)?;
    let (mean, spread) = (sperm.beat_hz_mean, sperm.beat_hz_spread);
    b.cite(
        claim::SPERM_MODEL,
        None,
        &[mean, spread, f64::from(sperm.n_sperm)],
    );

    // The draws, in order: the beat rates (two normal numbers at a time), then
    // for each voice its entry, its exit and its pan position.
    let mut rng = SplitMix64::new(b.seed.wrapping_add(sperm.seed));
    let n = sperm.n_sperm as usize;
    let mut beats = Vec::with_capacity(n + 1);
    while beats.len() < n {
        let (z0, z1) = rng.normal_pair();
        beats.extend([z0, z1].map(|z| (mean + spread * z).max(slowest).min(fastest)));
    }
    beats.truncate(n);
    let off_mean = |i: &usize| (beats[*i] - mean).abs();
    let winner = (0..n).min_by(|i, j| off_mean(i).total_cmp(&off_mean(j)));
    for (i, &beat_hz) in beats.iter().enumerate() {
        let enter_s = rng.uniform(0.0, 0.35 * d);
        let leave_s = rng.uniform(0.45 * d, 0.85 * d);
        let pan = rng.uniform(-0.8, 0.8);
        let wins = winner == Some(i);
        let name = format!("sperm {}", i + 1);
        let mut claims = vec![
            claim::SPERM_VISCOUS,
            claim::SPERM_DILUTED,
            claim::SPERM_MODEL,
            claim::SPERM_VOICES,
        ];
        let sound = Sound::Flutter {
            beat_hz,
            octaves: 4,
            depth: 0.45,
            enter_s,
            // The winner stays to the end and, for the last 30 %, beats at the hyperactivated rate.
            leave_s: if wins { d } else { leave_s },
            ramp_s: 3.0,
            switch: wins.then_some(Switch {
                at_s: 0.7 * d,
                beat_hz: hyperactivated,
            }),
        };
        if wins {
            claims.push(claim::SPERM_HYPERACTIVATED);
        }
        let gain = if wins { 0.12 * 1.6 } else { 0.12 };
        b.layer(M, &name, &claims, gain, if wins { 0.0 } else { pan }, sound);
        let pitch = octave_transpose(beat_hz, 4)?;
        b.row(
            M,
            &format!("{name} flagellar beat"),
            format!("{beat_hz:.1} Hz{DRAWN}"),
            enter_s,
            format!(
                "flutter {beat_hz:.1} Hz; pitch {pitch:.0} Hz ({})",
                note(pitch)?
            ),
            &claims,
        );
    }
    let swell = Sound::Swell {
        hz: midi_to_hz(40.0)?,
        rise_s: 4.0,
    };
    b.layer(M, "fusion swell", &[], 0.25, 0.0, swell);
    b.row(
        M,
        "sperm-egg fusion",
        "t = 0 of egg activation".to_owned(),
        d,
        "swell on E2 leading into movement II".to_owned(),
        &[],
    );
    Ok(())
}

/// Movement II: the egg's calcium oscillations, zinc sparks and CaMKII activity.
fn activation(b: &mut Builder, options: &Options) -> Result<Activation> {
    const M: usize = 1;
    let (start, d) = b.span(M);
    let mut params = EggActivationParams::preset(options.species.as_str())?;
    params.seed = params.seed.wrapping_add(b.seed);
    let c = curves(&params, options.trace.as_ref())?;
    let modelled = options.trace.is_none();
    // The calcium's own times are the model's, or read from the measured trace.
    let mark = if modelled { MODEL } else { "" };
    let real_span_s = c.span();
    let speedup = real_span_s / d; // real seconds per audio second
    let time = TimeMap::new(speedup, start)?;
    // Whether an hour tick or a chord voice gets a note: not in the last
    // billionth of the trace, which in practice is its very end (the events
    // lie on a one-second grid and the ticks on whole hours). Real time
    // decides, with that margin, because nothing at the trace's end is exact:
    // the span is the last time minus the first, and the audio time of the
    // end, real / speedup, comes out as the movement's end, just below it or
    // just above it. Before the margin a voice's length, d - at, is above 0.
    let before_end = |real: f64| real < real_span_s * (1.0 - 1e-9);
    b.row(
        M,
        "time compression",
        format!("{:.2} h real{mark}", real_span_s / 3600.0),
        0.0,
        format!("1 audio second = {0} real seconds (x{0})", factor(speedup)),
        &[],
    );

    // The moving oviduct: a low drone whose loudness flutters at the ciliary beat rate.
    let cilia = match options.species {
        Species::Human => claim::CILIA_HUMAN,
        Species::Mouse => claim::CILIA_MOUSE,
    };
    let flutter_hz = b.measured(cilia)?;
    let drone_hz = midi_to_hz(28.0)?;
    let drone = Sound::Drone {
        hz: drone_hz,
        partials: vec![0.5, 0.35, 0.2, 0.12],
        flutter_hz,
        flutter_depth: 0.12,
        rise_s: 6.0,
    };
    b.layer(M, "oviduct cilia drone", &[cilia], 0.18, 0.0, drone);
    b.row(
        M,
        "oviduct cilia / micro-vibration bed",
        format!("{flutter_hz:.1} Hz flutter"),
        0.0,
        format!("E1 {drone_hz:.1} Hz drone + harmonics, loudness flutter at the measured ciliary beat rate"),
        &[cilia],
    );

    // Calcium: the pad's loudness and brightness, and a low mallet at every
    // spike onset. The claim says how the calcium and its onsets are known:
    // the model's trace, or the rule by which a measured trace is read.
    let calcium = if modelled {
        claim::CALCIUM
    } else {
        claim::MEASURED_TRACE
    };
    b.cite(calcium, None, &c.onsets);
    let mut chord = Vec::new();
    for m in [40.0, 47.0, 52.0, 54.0, 59.0] {
        chord.push(midi_to_hz(m)?); // E2 B2 E3 F#3 B3: open, unresolved
    }
    let pad = Sound::Pad {
        chord_hz: chord,
        partials: 6,
        floor: 0.08,
        exponent: 0.6,
        exponent_step: 0.35,
        spread: 0.15,
    };
    b.layer(M, "calcium pad", &[calcium], 0.09, 0.0, pad);
    let mut spikes = Vec::new();
    for (i, &onset) in c.onsets.iter().enumerate() {
        let at = onset / speedup;
        if at < d - 1.0 {
            spikes.push((onset, (i + 1) as f64));
            b.row(
                M,
                &format!("Ca2+ spike {}", i + 1),
                format!("{:.1} min{mark}", onset / 60.0),
                at,
                "pad brightens with [Ca2+]; low mallet E3 at onset".to_owned(),
                &[calcium],
            );
        }
    }
    let mallet = Mapping {
        time,
        pitch: midi(52.0),
        gain_db: level(0.20)?,
        pan: constant(0.0),
        duration_s: constant(2.5),
        instrument: Instrument::ModalChime { brightness: 0.4 },
    };
    b.notes("calcium spikes", mallet, &spikes, Some(calcium));

    // A context cue: a faint high tick at every real hour before the trace's
    // end. The model's time 0 is fusion; a measured trace's is its first
    // sample, whenever that was.
    let since = if modelled {
        "after fusion"
    } else {
        "into the trace"
    };
    let mut hours = Vec::new();
    for h in 1..=(real_span_s / 3600.0).floor() as u32 {
        let real = 3600.0 * f64::from(h);
        let at = real / speedup;
        if before_end(real) {
            hours.push((real, f64::from(h)));
            b.row(
                M,
                &format!("real-time marker: {h} h"),
                format!("{h} h {since}"),
                at,
                "faint high tick (context cue, one per real hour)".to_owned(),
                &[claim::HOUR_MARKERS],
            );
        }
    }
    let tick = Mapping {
        time,
        pitch: midi(96.0),
        gain_db: level(0.05)?,
        pan: constant(0.6),
        duration_s: constant(0.3),
        instrument: Instrument::ModalChime { brightness: 0.3 },
    };
    b.notes("hour markers", tick, &hours, Some(claim::HOUR_MARKERS));

    // Zinc sparks (a model output, so only with the model trace): a burst of
    // chimes for each, and an FM bell on the first.
    if modelled {
        let sparks = zinc_sparks(&params, &c.onsets)?;
        let sizes: Vec<f64> = sparks.iter().map(|s| s.1).collect();
        b.cite(claim::ZINC_SIZES, None, &sizes);
        b.cite(claim::ZINC_DELAY, None, &[params.zinc_delay_s]);
        let scale = Scale::major_pentatonic(4)?; // E major pentatonic
        let (low, high) = (88, 104); // E6 to G#7
        let bars: Vec<f64> = (low..=high)
            .filter(|&m| scale.quantise(m as f64).is_ok_and(|q| q == m))
            .map(|m| m as f64)
            .collect();
        // The egg model's own seed, as in the earlier piece: these draws repeat
        // the uniform numbers that jitter the model's spike intervals.
        let mut rng = SplitMix64::new(params.seed);
        for (j, &(real, size)) in sparks.iter().enumerate() {
            let at = real / speedup;
            let grains = ((220.0 * size) as usize).max(3);
            let name = format!("zinc spark {}", j + 1);
            if at < d {
                // The draws, in order, for each grain: its bar, then its delay.
                let burst: Vec<(f64, f64)> = (0..grains)
                    .map(|g| {
                        let bar = bars
                            [((rng.next_f64() * bars.len() as f64) as usize).min(bars.len() - 1)];
                        let delay = rng.uniform(0.0, 1.6) * (g as f64 / grains as f64);
                        (delay, bar)
                    })
                    .collect();
                let (low, high) = (low as f64, high as f64);
                let chime = Mapping {
                    // The burst is ornament in audio time: a point is (seconds
                    // after the spark's place in the audio, MIDI note), both
                    // drawn at random. The spark's own time is the map's
                    // offset and its size sets the number and level of the
                    // chimes; the series cites the piece's claim that says so,
                    // not the model's claim about the spark.
                    time: TimeMap::new(1.0, start + at)?,
                    pitch: PitchMap::Midi {
                        map: clamped(low, high, low, high),
                        scale: Some(scale.clone()),
                    },
                    gain_db: level(0.09 * (0.6 + 3.0 * size))?,
                    pan: clamped(low, high, -1.0, 1.0),
                    duration_s: constant(2.2),
                    instrument: Instrument::ModalChime { brightness: 1.1 },
                };
                b.notes(&name, chime, &burst, Some(claim::ZINC_BURST));
                if j == 0 {
                    let bell = Mapping {
                        time,
                        pitch: midi(76.0),
                        gain_db: level(0.22)?,
                        pan: constant(0.0),
                        duration_s: constant(7.0),
                        instrument: Instrument::FmBell {
                            ratio: 1.4,
                            index: 10.0,
                        },
                    };
                    b.notes(
                        "zinc spark bell",
                        bell,
                        &[(real, size)],
                        Some(claim::ZINC_DELAY),
                    );
                }
            }
            b.row(
                M,
                &name,
                format!("{:.1} min; size {size:.3}{MODEL}", real / 60.0),
                at,
                format!("{grains} chime grains (E6 pentatonic); FM bell on spark 1"),
                &[claim::ZINC_SIZES, claim::ZINC_DELAY, claim::ZINC_BURST],
            );
        }
    }

    // CaMKII: its activity is the level of a high shimmer, and a chord voice
    // enters each time its integrated activity crosses an event threshold.
    let mut shimmer_hz = Vec::new();
    for m in [83.0, 90.0] {
        shimmer_hz.push(midi_to_hz(m)?);
    }
    let shimmer = Sound::Shimmer {
        hz: shimmer_hz,
        amps: vec![1.0, 0.4],
    };
    b.layer(M, "CaMKII shimmer", &[claim::CAMKII], 0.035, 0.3, shimmer);
    let thresholds: Vec<f64> = params.event_thresholds.iter().map(|e| e.1).collect();
    b.cite(claim::THRESHOLDS, None, &thresholds);
    let voices = [59.0, 64.0, 68.0, 71.0, 76.0]; // B3 E4 G#4 B4 E5: an E major chord builds up
    let place = clamped(voices[0], voices[4], -0.5, 0.5);
    let events = activation_events(&c.grid, &c.progress, &params)?;
    for (((name, real), &threshold), &voice) in events.iter().zip(&thresholds).zip(&voices) {
        let at = real / speedup;
        // An event at the very end of the trace has no note: the row says so.
        let sounds = before_end(*real);
        if sounds {
            let enter = Mapping {
                time,
                pitch: midi(voice),
                gain_db: level(0.07)?,
                pan: constant(place.map_value(voice)?),
                duration_s: constant(d - at), // held to the end of the movement
                instrument: Instrument::SoftVoice {
                    vibrato_hz: 5.0,
                    vibrato_cents: 8.0,
                },
            };
            b.notes(name, enter, &[(*real, threshold)], Some(claim::THRESHOLDS));
        }
        // A model output with a measured trace too: the decoder places it.
        let voice = note(midi_to_hz(voice)?)?;
        let mapping = if sounds {
            format!("voice {voice} enters (CaMKII progress threshold)")
        } else {
            format!(
                "no note: voice {voice} would enter as the movement ends (CaMKII progress threshold)"
            )
        };
        b.row(
            M,
            name,
            format!("{:.1} min{MODEL}", real / 60.0),
            at,
            mapping,
            &[claim::THRESHOLDS, claim::CAMKII],
        );
    }
    Ok(Activation {
        params,
        trace: options.trace.clone(),
        real_span_s,
        speedup,
    })
}

/// Movement III: with N cells, harmonics 1 to N of C2 sound; the embryo climbs
/// the harmonic series.
fn cleavage(b: &mut Builder) -> Result<()> {
    const M: usize = 2;
    let (start, d) = b.span(M);
    let f0 = midi_to_hz(36.0)?; // C2

    // The cell count as steps (hours after insemination, cells, claim): one
    // cell at insemination, the dataset's mean division times, and after the
    // last of them an assumed climb to 32 cells at compaction.
    let timeline = claim::CLEAVAGE_TIMELINE;
    let mut steps: Vec<(f64, u32, &str)> = vec![(0.0, 1, timeline)];
    let mut divisions: Vec<&bio::Rhythm> = bio::rhythms()
        .iter()
        .filter(|r| r.series.as_deref() == Some(bio::CLEAVAGE_SERIES))
        .collect();
    divisions.sort_by(|x, y| x.at.unwrap_or(0.0).total_cmp(&y.at.unwrap_or(0.0)));
    for r in divisions {
        let cells = r.at.ok_or_else(|| {
            GenesisError::text("claim", "a division record with its cell count", &r.id)
        })?;
        steps.push((b.measured(&r.id)?, cells as u32, r.id.as_str()));
    }
    let (last_division_h, last_cells, _) = steps[steps.len() - 1];
    let morula_h = b.measured(claim::MORULA)?;
    for (cells, share) in [(12, 0.35), (16, 0.6), (24, 0.85), (32, 1.0)] {
        if cells > last_cells {
            let hours = last_division_h + share * (morula_h - last_division_h);
            steps.push((hours, cells, timeline));
        }
    }
    let cavity_h = b.measured(claim::BLASTULATION)?;
    let expanded_h = b.measured(claim::EXPANDED)?;
    let span_h = expanded_h + PAST_EXPANDED_H;
    let hours_per_s = span_h / d;
    let time = TimeMap::new(3600.0 * hours_per_s, start)?;
    b.row(
        M,
        "time compression",
        // The measured time to the expanded blastocyst, and the piece's own hours after it.
        format!("{span_h:.2} h real: {expanded_h:.2} h + {PAST_EXPANDED_H:.0} h{ASSUMED}"),
        0.0,
        format!("1 audio second = {hours_per_s:.2} real hours; harmonic k = {f0:.1} x k Hz"),
        &[claim::EXPANDED, timeline],
    );

    // A chime one octave above a stage's top harmonic marks it: pitch = cells · 2·f0.
    let chime = Mapping {
        time,
        pitch: PitchMap::Hz {
            map: ParamMap::Linear {
                x_lo: 0.0,
                x_hi: 1.0,
                out_lo: 0.0,
                out_hi: octave_transpose(f0, 1)?,
                clamp: false,
            },
        },
        gain_db: level(0.12)?,
        pan: constant(0.0),
        duration_s: constant(2.0),
        instrument: Instrument::ModalChime { brightness: 0.8 },
    };
    let mut sounding = 0;
    for (hours, cells, source) in steps {
        let at = hours / hours_per_s;
        for (j, k) in (sounding + 1..=cells).enumerate() {
            let hz = harmonic(f0, i64::from(k))?;
            let enter_s = at + 0.25 * j as f64; // divisions are not synchronous: stagger the new voices
            if hz > 9000.0 || enter_s >= d {
                continue;
            }
            let name = format!("harmonic {k}");
            let k = f64::from(k);
            let sound = Sound::Harmonic {
                hz,
                phase: k,
                enter_s,
                rise_s: 0.6,
            };
            let pan = (k * 0.618) % 1.0 * 1.4 - 0.7;
            b.layer(M, &name, &[source], 0.06 / k.sqrt(), pan, sound);
        }
        let stage = format!("{cells}-cell stage");
        if (cells <= 8 || cells == 16 || cells == 32) && at < d {
            b.notes(
                &stage,
                chime.clone(),
                &[(3600.0 * hours, f64::from(cells))],
                Some(source),
            );
        }
        let top = harmonic(f0, i64::from(cells))?;
        // The stages after the dataset's last division time are assumed.
        let mark = if cells > last_cells { ASSUMED } else { "" };
        b.row(
            M,
            &stage,
            format!("{hours:.2} h{mark}"),
            at,
            format!(
                "harmonics {}-{cells} enter (top = {top:.0} Hz, {})",
                sounding + 1,
                note(top)?
            ),
            &[source],
        );
        sounding = cells;
    }

    // The blastocoel cavity: a slow breath of filtered pink noise.
    let breath = Sound::Breath {
        cutoff_hz: 900.0,
        noise_seed: b.seed + SEED_BREATH,
        enter_s: cavity_h / hours_per_s,
        rise_s: 6.0,
        swell_hz: 0.1,
        swell_depth: 0.4,
    };
    b.layer(
        M,
        "blastocoel breath",
        &[claim::BLASTULATION],
        0.5 * 0.12,
        0.0,
        breath,
    );
    b.row(
        M,
        "blastocoel cavity forms",
        format!("{cavity_h:.2} h"),
        cavity_h / hours_per_s,
        "filtered-noise 'breath' at 0.1 Hz".to_owned(),
        &[claim::BLASTULATION],
    );
    Ok(())
}

/// Movement IV: the embryonic heart rate, each beat at its real tempo, while
/// the gestational weeks pass in seconds.
fn heart(b: &mut Builder) -> Result<()> {
    const M: usize = 3;
    /// When the first beat sounds and when the beats reach their full level, in seconds.
    const FIRST_BEAT_S: f64 = 2.0;
    const FULL_LEVEL_S: f64 = 6.0;
    let (start, d) = b.span(M);

    // The surroundings: low-passed pink noise, a slower heartbeat and a held chord.
    let whoosh = Sound::Whoosh {
        cutoff_hz: 350.0,
        noise_seed: b.seed + SEED_WHOOSH,
        rise_s: 5.0,
    };
    b.layer(M, "low noise bed", &[], 0.10, 0.0, whoosh);
    let maternal_bpm = 72.0; // an artistic assumption: the dataset has no record for it
    let maternal = Sound::Heartbeat {
        bpm: maternal_bpm,
        hz: 38.0,
    };
    b.layer(
        M,
        "maternal heartbeat",
        &[claim::MATERNAL_HEARTBEAT],
        0.55,
        -0.25,
        maternal,
    );
    b.row(
        M,
        "mother's heartbeat",
        format!("{maternal_bpm:.0} bpm (assumed)"),
        0.0,
        "steady tempo, left; an artistic assumption, not a measured value".to_owned(),
        &[claim::MATERNAL_HEARTBEAT],
    );
    for (name, midi_note, gain) in [("C3", 48.0, 0.05), ("G3", 55.0, 0.04), ("E4", 64.0, 0.035)] {
        let voice = Sound::Voice {
            hz: midi_to_hz(midi_note)?,
            vibrato_hz: 5.0,
            vibrato_cents: 6.0,
        };
        b.layer(M, &format!("closing chord {name}"), &[], gain, 0.0, voice);
    }

    // The embryo's heart: the gestational age runs over the weeks the dataset
    // covers while each beat lasts 60 / bpm real seconds. A beat's data point
    // is its time in the movement and its age by that sweep, an assumption of
    // the piece, which is the claim its layer cites; the rate at that age is
    // the dataset's interpolation between two weekly medians, and is heard as
    // the gap to the next beat.
    let (first_week, last_week) = heart_rate_weeks()?;
    for r in bio::rhythms() {
        if r.series.as_deref() == Some(bio::HEART_RATE_SERIES) {
            b.measured(&r.id)?;
        }
    }
    b.cite(claim::HEART_RATE, None, &[first_week, last_week]);
    let weeks = |t: f64| first_week + (last_week - first_week) * t / d;
    let claims = [claim::HEART_RATE, claim::HEART_AGE_SWEEP];
    let mut beats = Vec::new();
    let mut t = FIRST_BEAT_S;
    while t < d - 1.0 {
        let age = weeks(t);
        let bpm = bio::heart_rate_at(age)?;
        if beats.len() % 40 == 0 {
            b.row(
                M,
                &format!("embryo heart {age:.1} weeks GA"),
                format!("{bpm:.0} bpm{INTERPOLATED}"),
                t,
                "real tempo, right; gestational time compressed".to_owned(),
                &claims,
            );
        }
        beats.push((t, age));
        t += period_from_hz(hz_from_bpm(bpm)?)?;
    }
    let beat = Mapping {
        time: TimeMap::new(1.0, start)?, // real time: one second of heartbeat per second
        pitch: PitchMap::Hz {
            map: constant(70.0),
        },
        // The beats fade in: from a third of their level at the first beat to all of it.
        gain_db: clamped(
            weeks(FIRST_BEAT_S),
            weeks(FULL_LEVEL_S),
            amplitude_to_db(0.45 * FIRST_BEAT_S / FULL_LEVEL_S)?,
            amplitude_to_db(0.45)?,
        ),
        pan: constant(0.25),
        duration_s: constant(0.5), // one lub-dub
        instrument: Instrument::Heartbeat { bpm: 60.0 },
    };
    b.notes(
        "embryo heartbeat",
        beat,
        &beats,
        Some(claim::HEART_AGE_SWEEP),
    );
    Ok(())
}

/// Composes the piece: the notes as data series, the render settings and the
/// score. Nothing is rendered, so this is fast (a few milliseconds).
///
/// Every measured value is read from biological-rhythms-dataset and every
/// model output from egg-activation-models; each becomes one of the
/// manifest's sources with its claim id (and its DOI, for dataset records).
/// The options are checked first ([`Options::check`]), and every series is
/// run through sonification-core's `sonify` once, so a piece that composes
/// has notes that can be played.
pub fn compose(options: &Options) -> Result<Piece> {
    options.check()?;
    let sr = options.sample_rate;
    let seed = u64::from(options.seed);
    let gap = n_samples(GAP_S, sr)?;
    let mut movements = Vec::new();
    let mut frame = 0; // every movement starts on a whole frame
    for (i, (_, seconds)) in options.durations().into_iter().enumerate() {
        movements.push(Movement {
            name: NAMES[i].to_owned(),
            start_s: frame as f64 / f64::from(sr),
            duration_s: seconds,
            fade_out_s: FADES_S[i],
        });
        frame += n_samples(seconds, sr)? + gap;
    }
    let mut b = Builder {
        seed,
        movements,
        sources: Vec::new(),
        series: Vec::new(),
        layers: Vec::new(),
        score: Vec::new(),
    };
    approach(&mut b)?;
    let activation = activation(&mut b, options)?;
    cleavage(&mut b)?;
    heart(&mut b)?;
    let variant = match (options.trace.is_some(), options.species) {
        (true, _) => " (measured calcium trace)",
        (false, Species::Mouse) => " (mouse egg activation)",
        (false, Species::Human) => "",
    };
    let piece = Piece {
        options: options.clone(),
        info: ManifestInfo {
            title: format!("Genesis{variant}"),
            creator: CREATOR.to_owned(),
            licence: LICENCE.to_owned(),
            sources: b.sources,
        },
        series: b.series,
        plan: Plan {
            sample_rate: sr,
            seed,
            movements: b.movements,
            activation,
            layers: b.layers,
            master: Master {
                gap_s: GAP_S,
                reverb_t60_s: REVERB_T60_S,
                reverb_mix: 0.22,
                reverb_seed: seed + SEED_REVERB,
                fade_in_s: 1.0,
                fade_out_s: 4.0,
                target_rms_dbfs: -18.0,
                peak_ceiling_dbfs: -1.0,
                dither_seed: seed + SEED_DITHER,
            },
        },
        score: b.score,
    };
    piece.events()?;
    Ok(piece)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factors_below_ten_keep_two_digits() {
        let factors = [
            180.0, 499.6, 10.0, 9.96, 8.33, 2.5, 1.0, 0.4167, 0.1, 0.0417, 0.00167,
        ];
        let written: Vec<String> = factors.iter().map(|&x| factor(x)).collect();
        assert_eq!(
            written,
            [
                "180", "500", "10", "10.0", "8.3", "2.5", "1.0", "0.42", "0.10", "0.042", "0.0017"
            ]
        );
    }
}
