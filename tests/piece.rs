// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Tests of the piece on short, low-rate renders: its structure against the
//! earlier piece's score, where its numbers come from, determinism, the check
//! of its artefacts against each other, input validation and the command-line
//! tool. The full-length piece is in `tests/released.rs`.

use biological_rhythms_dataset as bio;
use fertilization_sonification::{
    MIN_MOVEMENT_S, Options, Piece, Record, Sound, Species, Trace, check, compose,
    manifest_from_json, mix, rebuild, render, score_csv, score_from_json,
};
use sonification_core::ParamMap;
use std::path::PathBuf;
use std::process::Command;

/// A piece of four 6 s movements at 2 kHz: quick to render, also in a debug build.
fn short(seed: u32) -> Options {
    Options {
        approach_seconds: 6.0,
        activation_seconds: 6.0,
        cleavage_seconds: 6.0,
        heart_seconds: 6.0,
        sample_rate: 2000,
        seed,
        ..Options::default()
    }
}

/// Two pulses of calcium over 50 minutes, sampled every 20 s from t = 100 s.
fn trace() -> Trace {
    let t: Vec<f64> = (0..151).map(|i| 100.0 + 20.0 * f64::from(i)).collect();
    let values = t
        .iter()
        .map(|t| {
            0.05 + 0.9
                * f64::sin((t - 100.0) / 3000.0 * 3.0 * std::f64::consts::PI)
                    .max(0.0)
                    .powi(2)
        })
        .collect();
    Trace { t, values }
}

/// The value of a dataset record.
fn measured(id: &str) -> f64 {
    bio::get(id).unwrap().value.unwrap()
}

/// The released piece keeps the earlier piece's structure, row for row, and
/// its audio times wherever those depend neither on a random draw nor on a
/// value the dataset has since corrected. The fixture says which rows those
/// are, and why the others are not comparable.
#[test]
fn the_released_piece_has_the_earlier_structure() {
    let piece = compose(&Options::default()).unwrap();
    let fixture = include_str!("fixtures/earlier_score.csv");
    let earlier: Vec<Vec<&str>> = fixture
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("movement,"))
        .map(|l| l.split(',').collect())
        .collect();
    assert_eq!(piece.score.len(), earlier.len());
    // The gestational age in an 'embryo heart' row follows the dataset's range.
    let event = |text: &str| match text.strip_prefix("embryo heart") {
        Some(_) => "embryo heart".to_owned(),
        None => text.to_owned(),
    };
    let (mut fixed, mut dataset, mut worst) = (0, 0, 0.0_f64);
    for (row, was) in piece.score.iter().zip(&earlier) {
        let [movement, text, audio_s, basis, tolerance] = was[..] else {
            panic!("{was:?}")
        };
        assert_eq!(
            (row.movement.as_str(), event(&row.event)),
            (movement, event(text))
        );
        if basis == "random" {
            continue;
        }
        let (was_s, tolerance): (f64, f64) = (audio_s.parse().unwrap(), tolerance.parse().unwrap());
        let off = (row.audio_s - was_s).abs();
        assert!(off <= tolerance, "{text}: {} was {was_s}", row.audio_s);
        match basis {
            "fixed" => fixed += 1,
            "dataset" => {
                dataset += 1;
                worst = worst.max(off);
            }
            other => panic!("unknown basis {other}"),
        }
    }
    assert_eq!((fixed, dataset), (15, 16));
    eprintln!("rows moved by dataset values: at most {worst:.2} s");
    // The movements start where they did: after 34, 120 and 75 s and a 1.5 s gap each.
    let starts: Vec<f64> = piece.plan.movements.iter().map(|m| m.start_s).collect();
    assert_eq!(starts, [0.0, 35.5, 157.0, 233.5]);
    assert_eq!(
        piece
            .plan
            .movements
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["I Approach", "II Activation", "III Cleavage", "IV Heart"]
    );
    assert!(
        score_csv(&piece.score)
            .starts_with("movement,biological event,real value / time,audio time (s),mapping\n")
    );
}

/// The layers of the released piece: which sounds are notes (events of the
/// manifest) and which are continuous layers (render settings).
#[test]
fn notes_are_events_and_everything_else_is_a_render_setting() {
    let piece = compose(&Options::default()).unwrap();
    let names: Vec<&str> = piece.series.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names[..4],
        [
            "calcium spikes",
            "hour markers",
            "zinc spark 1",
            "zinc spark bell"
        ]
    );
    assert_eq!(names[4], "Cortical granule exocytosis / zona block");
    assert_eq!(
        names[9..],
        [
            "1-cell stage",
            "2-cell stage",
            "3-cell stage",
            "4-cell stage",
            "5-cell stage",
            "6-cell stage",
            "7-cell stage",
            "8-cell stage",
            "16-cell stage",
            "32-cell stage",
            "embryo heartbeat",
        ]
    );
    let points = |name: &str| {
        piece
            .series
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .times
            .len()
    };
    assert_eq!(
        (
            points("calcium spikes"),
            points("hour markers"),
            points("zinc spark 1")
        ),
        (21, 5, 33)
    );
    assert_eq!(piece.events().unwrap().len(), 256);
    // A layer's claim says how its points are known. The burst's points (a delay
    // and a note, both drawn) and the hour ticks cite the piece's own claims that
    // say they carry no data; the bell carries the spark's time and size.
    let claim = |name: &str| {
        let series = piece.series.iter().find(|s| s.name == name).unwrap();
        series.claim.clone().unwrap()
    };
    assert_eq!(claim("zinc spark 1"), "genesis:ZINC-BURST");
    assert_eq!(claim("hour markers"), "genesis:HOUR-MARKERS");
    assert_eq!(claim("zinc spark bell"), "egg:ZINC-SPARK-DELAY");
    let ornament = ["genesis:ZINC-BURST", "genesis:HOUR-MARKERS"];
    let carrying_data = piece
        .events()
        .unwrap()
        .iter()
        .filter(|e| !ornament.contains(&e.claim.as_deref().unwrap()))
        .count();
    assert_eq!(carrying_data, 256 - 33 - 5);
    // Movement I has no notes at all: its twelve voices and the swell are continuous.
    let count = |m: usize| piece.plan.layers.iter().filter(|l| l.movement == m).count();
    assert_eq!([count(0), count(1), count(2), count(3)], [13, 3, 33, 5]);
    let first = |m: usize| piece.plan.movements[m].start_s;
    let events = piece.events().unwrap();
    assert!(events.iter().all(|e| e.audio_s >= first(1)));
    // Every claim a series, a layer or a row names is one of the manifest's sources.
    let cited = |c: &String| piece.info.sources.iter().any(|s| &s.claim == c);
    assert!(
        piece
            .series
            .iter()
            .all(|s| s.claim.as_ref().is_some_and(cited))
    );
    assert!(piece.plan.layers.iter().flat_map(|l| &l.claims).all(cited));
    assert!(piece.score.iter().flat_map(|r| &r.claims).all(cited));
    let ledger = include_str!("../claims.yaml");
    for source in &piece.info.sources {
        let (prefix, _) = source.claim.split_once(':').unwrap();
        // This repository's own claims are in its ledger.
        if prefix == "genesis" {
            assert!(
                ledger.contains(&format!(
                    "- id: {}
",
                    source.claim
                )),
                "{}",
                source.claim
            );
        }
        assert!(
            ["bio", "egg", "genesis"].contains(&prefix),
            "{}",
            source.claim
        );
        // Dataset records are cited with their DOI and their value, read from the dataset.
        if let Ok(record) = bio::get(&source.claim) {
            assert_eq!(source.doi, record.sources[0].doi, "{}", source.claim);
            assert_eq!(source.values, [record.value.unwrap()], "{}", source.claim);
        } else {
            assert_eq!(source.doi, None, "{}", source.claim);
        }
    }
}

/// The score has no column for a claim or its level, so its text marks a
/// value that is not a measurement: a model output, an assumption, a draw, or
/// the dataset's interpolation between two measured medians. What is left
/// without a mark is the value of a dataset record or a point of a time scale
/// itself.
#[test]
fn the_score_marks_what_is_not_measured() {
    let piece = compose(&Options::default()).unwrap();
    let real = |event: &str| {
        let row = piece.score.iter().find(|r| r.event == event).unwrap();
        row.real.as_str()
    };
    // Measured means, with the dataset's two decimals.
    assert_eq!(real("2-cell stage"), "27.48 h");
    assert_eq!(real("6-cell stage"), "54.25 h");
    assert_eq!(real("blastocoel cavity forms"), "99.18 h");
    assert_eq!(real("1-cell stage"), "0.00 h");
    assert_eq!(real("32-cell stage"), "87.75 h (assumed)");
    assert_eq!(real("mother's heartbeat"), "72 bpm (assumed)");
    assert_eq!(real("zinc spark 1"), "1.0 min; size 0.150 (model)");
    assert_eq!(real("real-time marker: 1 h"), "1 h after fusion");
    // The heart rates lie between the weekly medians, at ages the piece's sweep sets.
    assert_eq!(real("embryo heart 6.6 weeks GA"), "120 bpm (interpolated)");
    assert_eq!(real("embryo heart 7.6 weeks GA"), "150 bpm (interpolated)");
    // Movement III spans the measured time to the expanded blastocyst and four assumed hours.
    let spans: Vec<&str> = piece
        .score
        .iter()
        .filter(|r| r.event == "time compression")
        .map(|r| r.real.as_str())
        .collect();
    let expanded = measured("bio:HUMAN-EMBRYO-TEB");
    assert_eq!(expanded, 110.82);
    assert_eq!(
        spans,
        [
            "6.00 h real (model)",
            "114.82 h real: 110.82 h + 4 h (assumed)"
        ]
    );
    let marks = [" (drawn)", " (assumed)", " (model)", " (interpolated)"];
    // The points of a time scale: the two origins and the full hours.
    let scale = |event: &str| {
        event == "sperm-egg fusion" || event == "1-cell stage" || event.starts_with("real-time ")
    };
    let (mut marked_rows, mut record_rows, mut scale_rows) = (0, 0, 0);
    for row in &piece.score {
        let has = |claim: &str| row.claims.iter().any(|c| c == claim);
        let stage = row.event.strip_suffix("-cell stage");
        let cells: Option<u32> = stage.map(|n| n.parse().unwrap());
        let mark = if row.event.ends_with("flagellar beat") {
            " (drawn)"
        } else if cells.is_some_and(|n| n > 8)
            || has("genesis:MATERNAL-HEARTBEAT")
            || (row.movement == "III Cleavage" && row.event == "time compression")
        {
            " (assumed)"
        } else if row.movement == "II Activation"
            && (row.event == "time compression" || row.claims.iter().any(|c| c.starts_with("egg:")))
        {
            " (model)"
        } else if has("bio:HEART-RATE-AT") {
            " (interpolated)"
        } else {
            ""
        };
        let marked = marks.iter().find(|m| row.real.ends_with(*m));
        assert_eq!(marked.copied().unwrap_or(""), mark, "{row:?}");
        if !mark.is_empty() {
            marked_rows += 1;
        } else if scale(&row.event) {
            scale_rows += 1;
        } else {
            // An unmarked value is a dataset record's: the row cites records
            // only, and its text starts with the value of one of them.
            assert!(!row.claims.is_empty(), "{row:?}");
            let values: Vec<f64> = row.claims.iter().map(|c| measured(c)).collect();
            let number: f64 = row.real.split(' ').next().unwrap().parse().unwrap();
            assert!(values.contains(&number), "{row:?}");
            record_rows += 1;
        }
    }
    // 12 voices; 4 late stages, a span and a heartbeat; 28 model rows; 5 heart rates.
    assert_eq!(
        (marked_rows, record_rows, scale_rows),
        (12 + 6 + 28 + 5, 9, 7)
    );
}

/// Every biological number of the piece is the dataset's or the egg model's.
#[test]
fn measured_values_come_from_the_dataset() {
    let piece = compose(&Options::default()).unwrap();
    let layer = |name: &str| {
        &piece
            .plan
            .layers
            .iter()
            .find(|l| l.name == name)
            .unwrap()
            .sound
    };
    let (slowest, fastest) = (
        measured("bio:HUMAN-SPERM-BEAT-VISCOUS"),
        measured("bio:HUMAN-SPERM-BEAT-DILUTED-SEMEN"),
    );
    let mut switches = 0;
    for l in piece
        .plan
        .layers
        .iter()
        .filter(|l| l.name.starts_with("sperm "))
    {
        let Sound::Flutter {
            beat_hz,
            octaves,
            switch,
            ..
        } = &l.sound
        else {
            panic!("{l:?}")
        };
        assert!((slowest..=fastest).contains(beat_hz) && *octaves == 4);
        if let Some(s) = switch {
            switches += 1;
            assert_eq!(s.beat_hz, measured("bio:HUMAN-SPERM-BEAT-HYPERACTIVATED"));
        }
    }
    assert_eq!(switches, 1);
    let Sound::Drone { flutter_hz, .. } = layer("oviduct cilia drone") else {
        panic!()
    };
    assert_eq!(*flutter_hz, measured("bio:HUMAN-OVIDUCT-CILIA-BEAT"));
    // The cell stages chime at the dataset's mean division times, as hours of real time.
    for cells in 2..=8 {
        let stage = piece
            .series
            .iter()
            .find(|s| s.name == format!("{cells}-cell stage"))
            .unwrap();
        let id = format!("bio:HUMAN-EMBRYO-T{cells}");
        assert_eq!(stage.claim.as_deref(), Some(id.as_str()));
        assert_eq!(stage.times, [3600.0 * measured(&id)]);
        assert_eq!(bio::cell_count_at(measured(&id)).unwrap(), cells);
    }
    // The heart beats 60 / bpm apart, with the dataset's rate at each beat's gestational age.
    let heart = piece
        .series
        .iter()
        .find(|s| s.name == "embryo heartbeat")
        .unwrap();
    // A beat's point is its time in the movement and its gestational age by
    // the piece's sweep over the weeks the dataset covers (6.5 to 10.5), so
    // the layer cites the piece's claim; the rate is the gap to the next beat.
    assert_eq!(heart.claim.as_deref(), Some("genesis:HEART-AGE-SWEEP"));
    for (t, age) in heart.times.iter().zip(&heart.values) {
        assert!((age - (6.5 + 4.0 * t / 70.0)).abs() < 1e-12);
    }
    for (t, age) in heart.times.windows(2).zip(&heart.values) {
        let bpm = bio::heart_rate_at(*age).unwrap();
        assert!(((t[1] - t[0]) - 60.0 / bpm).abs() < 1e-12);
    }
    assert_eq!(bio::heart_rate_at(heart.values[0] - 0.2).ok(), None); // the sweep starts at the first week covered
    // The egg model is the released human preset: 21 spikes, one zinc spark.
    assert_eq!(
        piece.plan.activation.params,
        fertilization_sonification::EggActivationParams::human()
    );
    assert_eq!(piece.plan.activation.real_span_s, 21_599.0);

    let mouse = compose(&Options {
        species: Species::Mouse,
        ..Options::default()
    })
    .unwrap();
    let drone = &mouse
        .plan
        .layers
        .iter()
        .find(|l| l.name == "oviduct cilia drone")
        .unwrap()
        .sound;
    let Sound::Drone { flutter_hz, .. } = drone else {
        panic!()
    };
    assert_eq!(*flutter_hz, measured("bio:MOUSE-OVIDUCT-CILIA-BEAT"));
    assert_eq!(
        mouse
            .series
            .iter()
            .filter(|s| s.name.starts_with("zinc spark"))
            .count(),
        4
    );
    assert_eq!(mouse.info.title, "Genesis (mouse egg activation)");
    // Movements I, III and IV are the same in both.
    let others = |p: &Piece| -> Vec<_> {
        p.plan
            .layers
            .iter()
            .filter(|l| l.movement != 1)
            .cloned()
            .collect()
    };
    assert_eq!(others(&mouse), others(&piece));
}

/// A measured trace replaces the model's calcium: its spikes are where it
/// rises through 0.5, and the zinc sparks, a model output, are left out.
#[test]
fn a_measured_trace_drives_movement_two() {
    let options = Options {
        trace: Some(trace()),
        ..short(0)
    };
    let piece = compose(&options).unwrap();
    assert_eq!(piece.info.title, "Genesis (measured calcium trace)");
    assert!(
        piece
            .series
            .iter()
            .all(|s| !s.name.starts_with("zinc spark"))
    );
    // The notes that carry the trace's data cite the claim that says how a
    // spike is read from it; the claim is in the ledger and among the sources,
    // with the spike times it gave.
    let rule = "genesis:MEASURED-TRACE";
    let spikes = &piece.series[0];
    assert_eq!(
        (spikes.name.as_str(), spikes.claim.as_deref()),
        ("calcium spikes", Some(rule))
    );
    assert_eq!(spikes.times, [260.0, 2260.0]); // seconds after the trace's first sample
    let pad = piece.plan.layers.iter().find(|l| l.name == "calcium pad");
    assert_eq!(pad.unwrap().claims, [rule]);
    let source = piece.info.sources.iter().find(|s| s.claim == rule).unwrap();
    assert_eq!((source.doi.as_ref(), &source.values), (None, &spikes.times));
    assert!(include_str!("../claims.yaml").contains("  - id: genesis:MEASURED-TRACE\n"));
    let cited = |c: &String| piece.info.sources.iter().any(|s| &s.claim == c);
    assert!(
        piece
            .series
            .iter()
            .all(|s| s.claim.as_ref().is_some_and(cited))
    );
    assert!(piece.score.iter().flat_map(|r| &r.claims).all(cited));
    assert!(piece.info.sources.iter().all(|s| !s.claim.contains("ZINC")));
    for row in piece.score.iter().filter(|r| r.event.starts_with("Ca2+")) {
        assert_eq!(row.claims, [rule]);
    }
    assert_eq!(piece.plan.activation.real_span_s, 3000.0);
    assert_eq!(piece.plan.activation.trace, options.trace);
    assert!(piece.series.iter().all(|s| s.name != "hour markers")); // 50 minutes: no full hour
    assert!(mix(&piece).unwrap().iter().all(|x| x.is_finite()));
    // The spike times are read from the trace; the five activation events are
    // still the model's, placed by its progress, which reaches 1 at the trace's end.
    let real = |event: &str| {
        let row = piece.score.iter().find(|r| r.event == event).unwrap();
        row.real.as_str()
    };
    assert_eq!(real("time compression"), "0.83 h real");
    assert_eq!(real("Ca2+ spike 1"), "4.3 min");
    let last = real("Pronuclei form; oscillations cease");
    assert!(last.ends_with(" min (model)"), "{last}");
    let minutes: f64 = last.strip_suffix(" min (model)").unwrap().parse().unwrap();
    assert!(minutes > 45.0 && minutes <= 50.0, "{last}");

    // A trace of two hours: the hour tick counts from the trace's first sample.
    let t: Vec<f64> = (0..=120).map(|i| 500.0 + 60.0 * f64::from(i)).collect();
    let values = (0..=120).map(|i| f64::from(u8::from(i % 30 < 3))).collect();
    let long = Options {
        trace: Some(Trace { t, values }),
        ..short(0)
    };
    let piece = compose(&long).unwrap();
    let row = |event: &str| piece.score.iter().find(|r| r.event == event).unwrap();
    assert_eq!(row("real-time marker: 1 h").real, "1 h into the trace");
    assert_eq!(piece.series[1].name, "hour markers");
    assert_eq!(piece.series[1].times, [3600.0]);

    // The model places an event where the integrated activity reaches its
    // share of the final total, so the events follow the calcium in the
    // recording, not the recording's end: one transient in the first minutes
    // of two hours gives all five within a quarter of an hour.
    let t: Vec<f64> = (0..=720).map(|i| 10.0 * f64::from(i)).collect();
    let values = t
        .iter()
        .map(|&t| f64::from(u8::from((60.0..240.0).contains(&t))))
        .collect();
    let early = Options {
        trace: Some(Trace { t, values }),
        ..Options::default()
    };
    let piece = compose(&early).unwrap();
    let minutes = |row: &fertilization_sonification::ScoreRow| -> f64 {
        let text = row.real.strip_suffix(" min (model)").unwrap();
        text.parse().unwrap()
    };
    let events: Vec<f64> = piece
        .score
        .iter()
        .filter(|r| r.claims.iter().any(|c| c == "egg:EVENT-THRESHOLDS"))
        .map(minutes)
        .collect();
    assert_eq!(events.len(), 5);
    assert!(events.windows(2).all(|w| w[0] <= w[1]) && events[4] < 15.0);
    assert_eq!(piece.plan.activation.real_span_s, 7200.0);

    // An event at the very end of the movement has no note, and its row says
    // so. Calcium that stays high to the end of a trace of 60 whole seconds
    // puts the last event at its last second, which is the movement's end;
    // the four before it are notes.
    let held = |last_s: f64| Options {
        trace: Some(Trace {
            t: vec![0.0, 30.0, last_s],
            values: vec![1.0, 1.0, 1.0],
        }),
        ..short(0)
    };
    let high = held(60.0);
    let piece = compose(&high).unwrap();
    let rows: Vec<_> = piece
        .score
        .iter()
        .filter(|r| r.claims.iter().any(|c| c == "egg:EVENT-THRESHOLDS"))
        .collect();
    let noted = |name: &str| piece.series.iter().any(|s| s.name == name);
    assert_eq!(rows.len(), 5);
    for row in &rows[..4] {
        assert!(noted(&row.event) && row.mapping.starts_with("voice "));
    }
    let end = piece.plan.movements[1].start_s + 6.0;
    assert_eq!(
        (rows[4].real.as_str(), rows[4].audio_s),
        ("1.0 min (model)", end)
    );
    assert!(!noted(&rows[4].event));
    assert_eq!(
        rows[4].mapping,
        "no note: voice E5 +0c would enter as the movement ends (CaMKII progress threshold)"
    );
    // The events lie on the decoder's one-second grid, so the same calcium
    // over 60.4 s has its last event at 60 s too, which is then before the
    // movement's end: a note of little length, 0.4 / 60.4 of the 6 s.
    let longer = compose(&held(60.4)).unwrap();
    let last = longer.score.iter().find(|r| r.event == rows[4].event);
    let last = last.unwrap();
    assert_eq!(last.real, "1.0 min (model)");
    assert_eq!(
        last.mapping,
        "voice E5 +0c enters (CaMKII progress threshold)"
    );
    let note = longer.series.iter().find(|s| s.name == last.event);
    let note = note.unwrap();
    let ParamMap::Constant { value: length } = note.mapping.duration_s else {
        panic!("{:?}", note.mapping.duration_s)
    };
    assert_eq!(note.times, [60.0]);
    assert!((length - 6.0 * 0.4 / 60.4).abs() < 1e-12, "{length}");
    // A trace shorter than its movement: the factor keeps two digits.
    assert_eq!(
        piece.score[13].mapping,
        "1 audio second = 10 real seconds (x10)"
    );
    let slow = compose(&Options {
        activation_seconds: 120.0,
        ..high
    })
    .unwrap();
    assert_eq!(
        (slow.score[13].event.as_str(), slow.score[13].real.as_str()),
        ("time compression", "0.02 h real")
    );
    assert_eq!(
        slow.score[13].mapping,
        "1 audio second = 0.50 real seconds (x0.50)"
    );

    // No transient is needed, for the five events or for a spike: the model
    // cannot show activation failing. A constant recording, which the CSV
    // reader turns into zeros, has no spike and all five events at its last
    // whole second: each without a note when that is the trace's end, and
    // each a note of little length when the trace goes on for half a second
    // more. A recording that only drifts and ripples is stretched to the
    // full range, so it crosses 0.5 and has spikes.
    let recorded = |csv: &str| {
        let trace = Some(Trace::from_csv(csv, 1.0).unwrap());
        compose(&Options { trace, ..short(0) }).unwrap()
    };
    let spikes = |piece: &Piece| {
        let spike = |r: &&fertilization_sonification::ScoreRow| r.event.starts_with("Ca2+");
        piece.score.iter().filter(spike).count()
    };
    let events = |piece: &Piece| -> Vec<(String, String)> {
        let rows = piece.score.iter();
        rows.filter(|r| r.claims.iter().any(|c| c == "egg:EVENT-THRESHOLDS"))
            .map(|r| (r.real.clone(), r.mapping.clone()))
            .collect()
    };
    let constant = recorded("0,2.0\n600,2.0\n1200,2.0\n");
    let at_the_end = events(&constant);
    assert_eq!((spikes(&constant), at_the_end.len()), (0, 5));
    for (real, mapping) in &at_the_end {
        assert_eq!(real, "20.0 min (model)");
        assert!(mapping.starts_with("no note: "), "{mapping}");
    }
    let half_more = recorded("0,2.0\n600,2.0\n1200.5,2.0\n");
    assert_eq!((spikes(&half_more), events(&half_more).len()), (0, 5));
    for (real, mapping) in events(&half_more) {
        assert_eq!(real, "20.0 min (model)");
        assert!(mapping.starts_with("voice "), "{mapping}");
    }
    // Real time decides whether an event has a note, with a margin of a
    // billionth of the trace, so the rule does not depend on how the audio
    // time of the trace's end is rounded. At the released length of 120 s,
    // 23 / (23 / 120) comes out just below 120 and 24 / (24 / 120) as 120:
    // both recordings have their five events at the trace's end, without a
    // note.
    let released = |csv: &str, time_unit_s: f64, activation_seconds: f64| {
        let trace = Some(Trace::from_csv(csv, time_unit_s).unwrap());
        compose(&Options {
            trace,
            activation_seconds,
            ..Options::default()
        })
        .unwrap()
    };
    let without_notes = |piece: &Piece, what: &str| {
        let rows = events(piece);
        assert_eq!(rows.len(), 5, "{what}");
        for (_, mapping) in rows {
            assert!(mapping.starts_with("no note: "), "{what}: {mapping}");
        }
    };
    for seconds in [23_u32, 24, 250, 1000, 1200, 2000] {
        let half = f64::from(seconds) / 2.0;
        let csv = format!("0,2.0\n{half},2.0\n{seconds},2.0\n");
        without_notes(&released(&csv, 1.0, 120.0), &csv);
    }
    // The span is the last time minus the first, times the time unit, so it
    // is a rounded number itself. The margin covers a span that comes out
    // just above a whole number of seconds: 256.1 - 100.1 gives just above
    // 156, and 8.3 min times 60 just above 498.
    for (csv, time_unit_s) in [
        ("100.1,2.0\n178.1,2.0\n256.1,2.0\n", 1.0),
        ("0,2.0\n4.15,2.0\n8.3,2.0\n", 60.0),
    ] {
        without_notes(&released(csv, time_unit_s, 120.0), csv);
    }
    // It does not cover a span that comes out just below one, a known limit
    // (genesis:MEASURED-TRACE): 256.03 - 100.03 gives just below 156, so the
    // decoder's grid ends at 155 s, and the five events there are notes,
    // held for the real second that is left: 120 / 156 s of audio.
    let below = released("100.03,2.0\n178.03,2.0\n256.03,2.0\n", 1.0, 120.0);
    let rows = events(&below);
    assert_eq!(rows.len(), 5);
    for (real, mapping) in rows {
        assert_eq!(real, "2.6 min (model)");
        assert!(mapping.starts_with("voice "), "{mapping}");
    }
    let voices: Vec<_> = below.series.iter().filter(|s| s.times == [155.0]).collect();
    assert_eq!(voices.len(), 5);
    for voice in voices {
        let ParamMap::Constant { value: length } = voice.mapping.duration_s else {
            panic!("{:?}", voice.mapping.duration_s)
        };
        assert!((length - 120.0 / 156.0).abs() < 1e-9, "{length}");
    }
    // The margin is a billionth of the trace: for 1000 s, an end half a
    // millionth of a second after the last whole second is inside it, and
    // an end two millionths after it is not.
    without_notes(
        &released("0,2.0\n500,2.0\n1000.0000005,2.0\n", 1.0, 120.0),
        "inside the margin",
    );
    let outside = events(&released("0,2.0\n500,2.0\n1000.000002,2.0\n", 1.0, 120.0));
    assert_eq!(outside.len(), 5);
    for (_, mapping) in outside {
        assert!(mapping.starts_with("voice "), "{mapping}");
    }
    // Nor is there a tick at the hour that is the trace's end: a recording of
    // one hour has none, whatever the movement's length, also when it does
    // not start at 0 (4096.02 - 496.02 comes out just above 3600), and one
    // of an hour and a second has one.
    let ticks = |piece: &Piece| {
        let tick =
            |r: &&fertilization_sonification::ScoreRow| r.event.starts_with("real-time marker");
        piece.score.iter().filter(tick).count()
    };
    for activation_seconds in [99.0, 120.0] {
        for csv in [
            "0,2.0\n1800,2.0\n3600,2.0\n",
            "496.02,2.0\n2296.02,2.0\n4096.02,2.0\n",
        ] {
            let hour = released(csv, 1.0, activation_seconds);
            assert_eq!(ticks(&hour), 0, "{activation_seconds}: {csv}");
            assert!(hour.series.iter().all(|s| s.name != "hour markers"));
            without_notes(&hour, csv);
        }
        let longer = released("0,2.0\n1800,2.0\n3601,2.0\n", 1.0, activation_seconds);
        assert_eq!(ticks(&longer), 1, "{activation_seconds}");
    }
    // A flat trace given as values is not stretched. At 0 it is the constant
    // recording above; at a level from 0.001 to 1 the model's activity is
    // steady, so the five events are spread through the trace, each at a
    // time of its own and with its note, and there is still no spike.
    let flat = |level: f64| {
        let (t, values) = (vec![0.0, 600.0, 1200.0], vec![level; 3]);
        let trace = Some(Trace { t, values });
        compose(&Options { trace, ..short(0) }).unwrap()
    };
    assert_eq!(events(&flat(0.0)), at_the_end);
    for level in [0.001, 0.3, 1.0] {
        let (piece, mut times) = (flat(level), Vec::new());
        for (real, mapping) in events(&piece) {
            assert!(!mapping.starts_with("no note"), "{level}: {mapping}");
            times.push(real);
        }
        times.dedup();
        assert_eq!((spikes(&piece), times.len()), (0, 5), "{level}: {times:?}");
        assert_eq!(times[4], "20.0 min (model)");
    }
    let rippling: String = (0..=3600)
        .map(|i| {
            let s = f64::from(i);
            format!("{i},{}\n", 1.0 + 0.02 * (s / 7.0).sin() + 0.0001 * s)
        })
        .collect();
    let rippling = recorded(&rippling);
    assert!(spikes(&rippling) >= 2, "{}", spikes(&rippling));
    assert_eq!(events(&rippling).len(), 5);
}

/// No note outlasts the gap after its movement, whatever the options, so a
/// movement's closing fade and the gap's silence cut nothing audible off, and
/// no note of one movement sounds in the next.
#[test]
fn every_note_ends_before_the_next_movement() {
    let mut checked = 0;
    for species in [Species::Human, Species::Mouse] {
        for seconds in [MIN_MOVEMENT_S, 6.37, 13.0, 75.0] {
            for (seed, sample_rate) in [(0, 200), (1, 8000), (12_345, 44_100), (u32::MAX, 48_000)] {
                let options = Options {
                    species,
                    approach_seconds: seconds,
                    activation_seconds: seconds,
                    cleavage_seconds: seconds,
                    heart_seconds: seconds,
                    seed,
                    sample_rate,
                    trace: None,
                };
                let piece = compose(&options).unwrap();
                let plan = &piece.plan;
                for e in piece.events().unwrap() {
                    let m = plan
                        .movements
                        .iter()
                        .rfind(|m| m.start_s <= e.audio_s)
                        .unwrap();
                    let (end, gap) = (m.start_s + m.duration_s, plan.master.gap_s);
                    assert!(e.audio_s < end, "{options:?}: a note starts in a gap");
                    assert!(e.audio_s + e.dur_s <= end + gap, "{options:?}: {e:?}");
                    checked += 1;
                }
            }
        }
    }
    // The count the claim gives: 32 pieces.
    assert_eq!(checked, 4272);
}

/// The same options give the same piece and the same bytes; the seed changes
/// every random element, and with it the audio.
#[test]
fn composing_and_rendering_are_deterministic() {
    let piece = compose(&short(5)).unwrap();
    assert_eq!(piece, compose(&short(5)).unwrap());
    assert_eq!(Piece::from_json(&piece.to_json().unwrap()).unwrap(), piece);
    let (a, b) = (render(&piece).unwrap(), render(&piece).unwrap());
    assert_eq!(a, b);
    assert_eq!(a.record.plan, piece.plan);
    // The full mix as samples is what the WAV file holds.
    let samples = mix(&piece).unwrap();
    assert_eq!(samples.len() as u64, 2 * a.record.audio.frames);
    assert_eq!(a.record.audio.frames, 2000 * (4 * 6 + 4 * 3 / 2 + 3) - 1); // movements, gaps, reverb tail (less a frame)
    assert_eq!(piece.plan.frame_count().unwrap(), a.record.audio.frames); // known before rendering
    let wav = signal_core::write_wav(&samples, 2, 2000, piece.plan.master.dither_seed).unwrap();
    assert_eq!(wav, a.wav);
    // Levels: the peak ceiling of -1 dBFS is kept, and the RMS target is not exceeded.
    assert!(a.record.audio.peak_dbfs <= -1.0 + 1e-9 && a.record.audio.rms_dbfs <= -18.0 + 1e-9);

    let other = compose(&short(6)).unwrap();
    assert_ne!(other.plan.layers[0], piece.plan.layers[0]); // another sperm voice
    assert_ne!(other.series[0].times, piece.series[0].times); // other spike times
    let c = render(&other).unwrap();
    assert_ne!(c.record.audio.sha256, a.record.audio.sha256);
    assert_ne!(c.record.stem_sha256, a.record.stem_sha256);
    // The structure does not depend on the seed.
    let names = |p: &Piece| {
        p.plan
            .layers
            .iter()
            .map(|l| l.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&other), names(&piece));
}

/// `check` ties the four artefacts together, and fails when any of them is changed.
#[test]
fn the_artefacts_check_against_each_other() {
    let out = render(&compose(&short(2)).unwrap()).unwrap();
    // The manifest's text, as render returns it and the record names it.
    let manifest_json = out.manifest_json.clone();
    assert_eq!(manifest_json, out.manifest.to_json().unwrap());
    assert_eq!(
        out.record.manifest_sha256,
        sonification_core::sha256_hex(manifest_json.as_bytes())
    );
    // Through JSON, as the command-line tool writes and reads them.
    let record = Record::from_json(&out.record.to_json().unwrap()).unwrap();
    assert_eq!(record, out.record);
    let manifest = manifest_from_json(&manifest_json).unwrap();
    assert_eq!(manifest, out.manifest);
    assert_eq!(rebuild(&record, &manifest).unwrap(), out.wav);

    let report = check(&record, &manifest_json, &out.stem_wav, &out.wav).unwrap();
    assert!(report.pass && report.manifest_matches && report.mix_reproduces && report.composed);
    assert!(report.stem.events_reproduce && report.stem.frames_match);
    assert_eq!(report.stem.wav_reproduces, Some(true));
    assert_eq!(report.layers.len(), manifest.layers.len());
    let total: usize = report.layers.iter().map(|l| l.events).sum();
    assert_eq!(total, manifest.events().count());
    assert!(
        report
            .layers
            .iter()
            .all(|l| l.matched <= l.events && l.matched_alone <= l.events)
    );

    let fails = |record: &Record, manifest: &str, stem: &[u8], wav: &[u8]| {
        let report = check(record, manifest, stem, wav).unwrap();
        assert!(!report.pass);
        report
    };
    // Another note in the manifest: it no longer is the record's, nor the stem's.
    let mut edited = manifest.clone();
    edited.layers[0].events[0].hz *= 2.0;
    let r = fails(&record, &edited.to_json().unwrap(), &out.stem_wav, &out.wav);
    assert!(!r.manifest_matches && r.stem.wav_reproduces == Some(false) && !r.mix_reproduces);
    // The same manifest, written differently: the same events, but not the text the record names.
    let compact = serde_json::to_string(&manifest).unwrap();
    let r = fails(&record, &compact, &out.stem_wav, &out.wav);
    assert!(!r.manifest_matches && r.stem.wav_reproduces == Some(true) && r.mix_reproduces);
    // Another render setting in the record: the full mix no longer reproduces.
    let mut louder = record.clone();
    louder.plan.layers[0].gain *= 1.01;
    let r = fails(&louder, &manifest_json, &out.stem_wav, &out.wav);
    assert!(r.manifest_matches && r.stem.wav_reproduces == Some(true) && !r.mix_reproduces);
    // Another full mix, or one changed sample of this one.
    let other = render(&compose(&short(3)).unwrap()).unwrap();
    assert!(!fails(&record, &manifest_json, &out.stem_wav, &other.wav).mix_reproduces);
    let mut flipped = out.wav.clone();
    flipped[1000] ^= 1;
    assert!(!fails(&record, &manifest_json, &out.stem_wav, &flipped).mix_reproduces);
    // Another stem.
    let r = fails(&record, &manifest_json, &other.stem_wav, &out.wav);
    assert_eq!(r.stem.wav_reproduces, Some(false));

    // The record's options are part of the tie: composing them again must give
    // the record's plan and the manifest's sources, layers and events.
    let not_composed = |change: fn(&mut Record)| {
        let mut edited = record.clone();
        change(&mut edited);
        let r = fails(&edited, &manifest_json, &out.stem_wav, &out.wav);
        assert!(!r.composed && r.manifest_matches && r.mix_reproduces);
    };
    not_composed(|r| r.options.seed = 5);
    not_composed(|r| r.options.species = Species::Mouse);
    not_composed(|r| r.options.heart_seconds = 60.0);
    not_composed(|r| r.options.sample_rate = 100); // options that cannot be composed
    not_composed(|r| r.plan.layers[0].claims = vec!["bio:NOT-A-RECORD".to_owned()]);
    not_composed(|r| r.plan.layers[0].name = "another name".to_owned());
    // The record's audio block describes the full mix: its frame count and its levels.
    let wrong_audio = |change: fn(&mut Record)| {
        let mut edited = record.clone();
        change(&mut edited);
        let r = fails(&edited, &manifest_json, &out.stem_wav, &out.wav);
        assert!(!r.mix_reproduces && r.composed && r.manifest_matches);
    };
    wrong_audio(|r| r.audio.frames = 1);
    wrong_audio(|r| r.audio.peak_dbfs = -30.0);
    wrong_audio(|r| r.audio.rms_dbfs += 1.0);
    // The software block is descriptive: it is not compared.
    let mut other_version = record.clone();
    other_version.software.version = "99.0.0".to_owned();
    let r = check(&other_version, &manifest_json, &out.stem_wav, &out.wav).unwrap();
    assert!(r.pass);
    // The record names the stem's hash too: another one is not this manifest's.
    let mut other_stem = record.clone();
    other_stem.stem_sha256 = "0".repeat(64);
    let r = fails(&other_stem, &manifest_json, &out.stem_wav, &out.wav);
    assert!(!r.manifest_matches && r.composed && r.mix_reproduces);
    // So are the title, the creator and the licence.
    let mut renamed = record.clone();
    renamed.title = "Another piece".to_owned();
    let r = fails(&renamed, &manifest_json, &out.stem_wav, &out.wav);
    assert!(!r.manifest_matches && !r.composed && r.mix_reproduces);
    // A piece changed by hand after composing renders, and its files belong
    // together, but its options no longer describe it: a render setting, a
    // note's data point, a source, a layer's name or the title.
    let by_hand = |change: fn(&mut Piece)| {
        let mut piece = compose(&short(2)).unwrap();
        change(&mut piece);
        let custom = render(&piece).unwrap();
        let files = (&custom.manifest_json, &custom.stem_wav, &custom.wav);
        let r = check(&custom.record, files.0, files.1, files.2).unwrap();
        assert!(!r.pass && !r.composed && r.manifest_matches && r.mix_reproduces);
        assert_eq!(r.stem.wav_reproduces, Some(true));
    };
    by_hand(|p| p.plan.layers[0].gain *= 0.5);
    by_hand(|p| p.series[0].times[0] += 1.0);
    by_hand(|p| p.series[0].name = "another layer".to_owned());
    by_hand(|p| p.info.sources[0].doi = Some("10.0000/another".to_owned()));
    by_hand(|p| p.info.title = "Another piece".to_owned());
}

/// `check` reports at every sample rate `compose` accepts. Below 501 Hz
/// sonification-core's default onset step of 1 ms rounds to no sample at all
/// and is refused; the check takes a step of one sample at every rate below
/// 1 kHz, and its byte comparisons, which need no detector, pass as at any
/// other rate.
#[test]
fn the_check_runs_at_the_lowest_sample_rates() {
    for sample_rate in [200, 300, 499, 500, 501] {
        let options = Options {
            sample_rate,
            ..short(1)
        };
        let out = render(&compose(&options).unwrap()).unwrap();
        let report = check(&out.record, &out.manifest_json, &out.stem_wav, &out.wav).unwrap();
        assert!(report.pass && report.composed, "{sample_rate} Hz");
        assert_eq!(report.stem.wav_reproduces, Some(true), "{sample_rate} Hz");
    }
}

/// Every public function rejects what it cannot use, with an error that names it.
#[test]
fn invalid_input_is_an_error_everywhere() {
    let name = |options: Options| compose(&options).unwrap_err().name();
    assert_eq!(
        name(Options {
            heart_seconds: 5.0,
            ..short(0)
        }),
        "heart_seconds"
    );
    assert_eq!(
        name(Options {
            approach_seconds: f64::INFINITY,
            ..short(0)
        }),
        "approach_seconds"
    );
    assert_eq!(
        name(Options {
            sample_rate: 0,
            ..short(0)
        }),
        "sample_rate"
    );
    let backwards = Trace {
        t: vec![0.0, 9.0, 3.0],
        values: vec![0.0, 1.0, 0.0],
    };
    assert_eq!(
        name(Options {
            trace: Some(backwards),
            ..short(0)
        }),
        "trace"
    );
    assert_eq!(Options::from_json("[]").unwrap_err().name(), "json");
    assert_eq!(Piece::from_json("{}").unwrap_err().name(), "json");
    assert_eq!(Piece::from_json("[]").unwrap_err().name(), "json");
    assert_eq!(score_from_json("{}").unwrap_err().name(), "json");
    assert_eq!(score_from_json("[[]]").unwrap_err().name(), "json");
    assert_eq!(
        Trace::from_csv("time,value\n", 1.0).unwrap_err().name(),
        "text"
    );

    let piece = compose(&short(0)).unwrap();
    let broken = |change: fn(&mut Piece)| {
        let mut p = piece.clone();
        change(&mut p);
        let (m, r) = (mix(&p).unwrap_err(), render(&p).unwrap_err());
        assert_eq!(m.name(), r.name());
        m.name()
    };
    assert_eq!(broken(|p| p.plan.sample_rate = 0), "sample_rate");
    assert_eq!(broken(|p| p.plan.seed = 1 << 60), "seed");
    assert_eq!(broken(|p| p.plan.movements.clear()), "movements");
    assert_eq!(broken(|p| p.plan.movements[3].start_s = 2.0), "start_s");
    assert_eq!(
        broken(|p| p.plan.movements[0].duration_s = f64::NAN),
        "duration_s"
    );
    assert_eq!(
        broken(|p| p.plan.movements[1].fade_out_s = -1.0),
        "fade_out_s"
    );
    assert_eq!(broken(|p| p.plan.master.gap_s = -1.0), "gap_s");
    assert_eq!(broken(|p| p.plan.master.reverb_t60_s = 0.0), "reverb_t60_s");
    assert_eq!(broken(|p| p.plan.master.fade_out_s = 1e6), "fade_out");
    assert_eq!(
        broken(|p| p.plan.master.target_rms_dbfs = f64::NAN),
        "target_rms_dbfs"
    );
    assert_eq!(
        broken(|p| p.plan.master.peak_ceiling_dbfs = 6.0),
        "peak_ceiling_dbfs"
    );
    assert_eq!(broken(|p| p.plan.layers[0].movement = 7), "movement");
    assert_eq!(broken(|p| p.plan.layers[0].gain = f64::INFINITY), "gain");
    assert_eq!(broken(|p| p.plan.layers[0].pan = -2.0), "position");
    assert_eq!(broken(|p| p.plan.activation.speedup = 0.0), "speedup");
    assert_eq!(broken(|p| p.plan.activation.params.jitter = 2.0), "jitter");
    assert_eq!(
        broken(|p| p.series[0].mapping.time.speedup = 0.0),
        "speedup"
    );
    assert_eq!(broken(|p| p.series[0].values.clear()), "values");
    // A sound's own parameters, and those the synthesis underneath checks.
    let sound = |change: fn(&mut Sound)| {
        let mut p = piece.clone();
        for layer in &mut p.plan.layers {
            change(&mut layer.sound);
        }
        mix(&p).unwrap_err().name()
    };
    assert_eq!(
        sound(|s| if let Sound::Flutter { ramp_s, .. } = s {
            *ramp_s = 0.0
        }),
        "ramp_s"
    );
    assert_eq!(
        sound(|s| if let Sound::Flutter { beat_hz, .. } = s {
            *beat_hz = -1.0
        }),
        "hz"
    );
    assert_eq!(
        sound(|s| if let Sound::Pad { partials, .. } = s {
            *partials = 0
        }),
        "partials"
    );
    assert_eq!(
        sound(|s| if let Sound::Shimmer { amps, .. } = s {
            amps.clear()
        }),
        "amps"
    );
    // A drone's partials are limited as a pad's are: an edited record cannot
    // ask for a sum of any length.
    assert_eq!(
        sound(|s| if let Sound::Drone { partials, .. } = s {
            *partials = vec![0.001; 200_000]
        }),
        "partials"
    );
    assert_eq!(
        sound(|s| if let Sound::Drone { partials, .. } = s {
            partials.clear()
        }),
        "partials"
    );
    assert_eq!(
        sound(|s| if let Sound::Pad { floor, .. } = s {
            *floor = -1.0
        }),
        "floor"
    );
    assert_eq!(
        sound(|s| if let Sound::Breath { cutoff_hz, .. } = s {
            *cutoff_hz = 0.0
        }),
        "cutoff_hz"
    );
    assert_eq!(
        sound(|s| if let Sound::Heartbeat { bpm, .. } = s {
            *bpm = 0.0
        }),
        "bpm"
    );
    assert_eq!(
        sound(|s| if let Sound::Voice { hz, .. } = s {
            *hz = f64::NAN
        }),
        "freq"
    );

    // A plain sine takes any finite frequency, 0 and below included: a pitch
    // must be above 0 only where the synthesis underneath says so.
    let silent = |change: fn(&mut Sound)| {
        let mut p = piece.clone();
        for layer in &mut p.plan.layers {
            change(&mut layer.sound);
        }
        assert!(mix(&p).unwrap().iter().all(|x| x.is_finite()));
    };
    silent(|s| {
        if let Sound::Swell { hz, .. } | Sound::Drone { hz, .. } | Sound::Harmonic { hz, .. } = s {
            *hz = 0.0
        }
    });
    silent(|s| {
        if let Sound::Shimmer { hz, .. } = s {
            hz[0] = -80.0
        }
    });
    assert_eq!(
        sound(|s| if let Sound::Pad { chord_hz, .. } = s {
            chord_hz[0] = 0.0
        }),
        "f0"
    );
    assert_eq!(
        sound(|s| if let Sound::Heartbeat { hz, .. } = s {
            *hz = 0.0
        }),
        "f0"
    );
    // The piece's length is known, or refused, before anything is rendered:
    // a reverb decay of half a sample or less is no impulse response.
    let mut p = piece.clone();
    assert_eq!(p.plan.frame_count().unwrap(), 2000 * 33 - 1);
    // The released lengths end one frame before or after 308 s at the three
    // sample rates the example page offers.
    let frames = |sample_rate| {
        let options = Options {
            sample_rate,
            ..Options::default()
        };
        compose(&options).unwrap().plan.frame_count().unwrap()
    };
    assert_eq!(
        [44_100, 22_050, 11_025].map(frames),
        [308 * 44_100 - 1, 308 * 22_050 - 1, 308 * 11_025 + 1]
    );
    p.plan.master.reverb_t60_s = 1e-9;
    let errors = (p.plan.frame_count().unwrap_err(), mix(&p).unwrap_err());
    assert_eq!(errors.0, errors.1);
    assert_eq!(errors.0.name(), "reverb_t60_s");
    // Exactly half a sample rounds to no frame; three quarters of one are a frame.
    p.plan.master.reverb_t60_s = 0.5 / 2000.0;
    assert_eq!(
        p.plan.frame_count().unwrap_err().to_string(),
        "reverb_t60_s must be a decay time of more than half a sample, short enough to render, got 0.00025"
    );
    p.plan.master.reverb_t60_s = 0.75 / 2000.0;
    assert_eq!(p.plan.frame_count().unwrap(), 2000 * 30);

    let out = render(&piece).unwrap();
    let manifest_json = out.manifest_json.clone();
    // A note that would end after the piece is refused before it is played.
    // Seventeen hours at 2 kHz are 120 million frames, which sonification-core
    // would render: the error must come without that render.
    let start = std::time::Instant::now();
    let mut long = piece.clone();
    long.series[0].mapping.duration_s = ParamMap::Constant { value: 60_000.0 };
    assert_eq!(mix(&long).unwrap_err().name(), "events");
    let e = render(&long).unwrap_err();
    let refused =
        "events must be over, in frames, by the end of the gap after the last movement, got 1200";
    assert!(e.to_string().starts_with(refused), "{e}");
    assert!(e.value() > 120e6 && e.value() < 120.1e6);
    let mut long = out.manifest.clone();
    long.layers[0].events[0].dur_s = 60_000.0;
    assert_eq!(rebuild(&out.record, &long).unwrap_err().name(), "events");
    // `check` reports on files it can render; for these it has an error.
    let checked = |record: &Record, manifest: &str| {
        check(record, manifest, &out.stem_wav, &out.wav)
            .unwrap_err()
            .name()
    };
    assert_eq!(checked(&out.record, &long.to_json().unwrap()), "events");
    let mut no_length = out.record.clone();
    no_length.plan.movements.clear();
    assert_eq!(checked(&no_length, &manifest_json), "movements");
    let waited = start.elapsed();
    assert!(waited.as_secs() < 20, "refusing took {waited:.1?}");
    // A record and a manifest that do not belong together. At two sample
    // rates they are an error that names the rate, for `rebuild` and for
    // `check`, whichever of the two is the higher.
    let other_rate = "sample_rate must be the sample rate of the record's plan, got 2000";
    let mut other = out.record.clone();
    for rate in [1000, 4000] {
        other.plan.sample_rate = rate;
        let e = rebuild(&other, &out.manifest).unwrap_err();
        assert_eq!(e.to_string(), other_rate, "{rate} Hz");
        let e = check(&other, &manifest_json, &out.stem_wav, &out.wav).unwrap_err();
        assert_eq!(e.to_string(), other_rate, "{rate} Hz");
    }
    let mut faster = out.manifest.clone();
    faster.render.sample_rate = 192_000;
    let e = check(
        &out.record,
        &faster.to_json().unwrap(),
        &out.stem_wav,
        &out.wav,
    )
    .unwrap_err();
    assert_eq!(e.to_string(), other_rate.replace("2000", "192000"));
    // A record whose own rate cannot be used is an error about that rate,
    // not about the manifest's, which is a valid one.
    for rate in [100, 0] {
        other.plan.sample_rate = rate;
        let unusable =
            format!("sample_rate must be from 200 to 192000 samples per second, got {rate}");
        let e = rebuild(&other, &out.manifest).unwrap_err();
        assert_eq!(e.to_string(), unusable);
        let e = check(&other, &manifest_json, &out.stem_wav, &out.wav).unwrap_err();
        assert_eq!(e.to_string(), unusable);
    }
    other = out.record.clone();
    other.plan.seed = 9;
    assert_eq!(rebuild(&other, &out.manifest).unwrap_err().name(), "seed");
    assert!(
        !check(&other, &manifest_json, &out.stem_wav, &out.wav)
            .unwrap()
            .pass
    );
    // Files that are not what they should be.
    let bad = |manifest: &str, stem: &[u8]| {
        check(&out.record, manifest, stem, &out.wav)
            .unwrap_err()
            .name()
    };
    assert_eq!(bad("{}", &out.stem_wav), "json");
    assert_eq!(bad("{", &out.stem_wav), "json");
    // A manifest as an array of its fields' values is not a manifest.
    let fields: serde_json::Value = serde_json::from_str(&manifest_json).unwrap();
    let values: Vec<_> = fields.as_object().unwrap().values().collect();
    let as_array = serde_json::to_string(&values).unwrap();
    assert_eq!(bad(&as_array, &out.stem_wav), "json");
    assert_eq!(
        manifest_from_json(&as_array).unwrap_err().to_string(),
        "json must be a JSON object, got \"an array\""
    );
    assert_eq!(
        bad(&manifest_json.replace("0.1-draft", "9"), &out.stem_wav),
        "schema"
    );
    assert_eq!(bad(&manifest_json, b"not a WAV file"), "bytes");
    let json = out.record.to_json().unwrap();
    assert_eq!(
        Record::from_json(&json.replace("genesis-piece/0.1", "x"))
            .unwrap_err()
            .name(),
        "schema"
    );
    assert_eq!(
        Record::from_json("{\"schema\": 1}").unwrap_err().name(),
        "json"
    );
}

/// A fresh folder for a test of the command-line tool.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("genesis-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn genesis(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_genesis"))
        .args(args)
        .output()
        .unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

/// The command-line tool writes the five files, and checks them.
#[test]
fn the_tool_writes_and_checks_a_piece() {
    let dir = folder("render");
    let out = dir.to_str().unwrap();
    let csv = dir.with_extension("csv");
    std::fs::write(
        &csv,
        "minutes,ratio\n0,1.0\n1,1.2\n2,3.0\n3,2.9\n4,1.1\n5,1.0\n",
    )
    .unwrap();
    let options = [
        "--out",
        out,
        "--species",
        "mouse",
        "--seed=4",
        "--sample-rate",
        "2000",
        "--approach-seconds",
        "6",
        "--activation-seconds=6",
        "--cleavage-seconds",
        "6",
        "--heart-seconds",
        "6",
        "--ca-trace",
        csv.to_str().unwrap(),
        "--ca-time-unit",
        "60",
    ];
    let (code, stdout, stderr) = genesis(&options);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stdout.lines().count(), 5, "{stdout}");
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let record =
        Record::from_json(&String::from_utf8(read("genesis_piece.json")).unwrap()).unwrap();
    assert_eq!(
        (record.options.species, record.options.seed),
        (Species::Mouse, 4)
    );
    assert_eq!(
        record.options.trace.as_ref().unwrap().t,
        [0.0, 60.0, 120.0, 180.0, 240.0, 300.0]
    );
    assert_eq!(record.title, "Genesis (measured calcium trace)");
    let manifest = String::from_utf8(read("genesis_manifest.json")).unwrap();
    let report = check(
        &record,
        &manifest,
        &read("genesis_events.wav"),
        &read("genesis.wav"),
    )
    .unwrap();
    assert!(report.pass);
    let score = String::from_utf8(read("genesis_score.csv")).unwrap();
    assert_eq!(score, score_csv(&compose(&record.options).unwrap().score));

    let (code, stdout, _) = genesis(&["check", out]);
    assert_eq!(code, Some(0), "{stdout}");
    assert!(stdout.ends_with("PASS\n") && !stdout.contains(": NO"));
    assert_eq!(stdout.matches("byte for byte: yes").count(), 3); // the score, the stem, the full mix
    // Each of the five files is part of the check: a changed one fails it,
    // with exit code 1, and a missing one is an error.
    let fails_after = |name: &str, change: &dyn Fn(&mut Vec<u8>), line: &str| {
        let original = read(name);
        let mut changed = original.clone();
        change(&mut changed);
        std::fs::write(dir.join(name), changed).unwrap();
        let (code, stdout, _) = genesis(&["check", out]);
        assert_eq!(code, Some(1), "{name}: {stdout}");
        assert!(stdout.ends_with("FAIL\n"), "{name}: {stdout}");
        assert!(
            stdout.contains(&format!("{line}: NO\n")),
            "{name}: {stdout}"
        );
        std::fs::write(dir.join(name), original).unwrap();
    };
    fails_after(
        "genesis.wav",
        &|wav| wav[500] ^= 1,
        "full mix is the record's settings and the manifest's events, byte for byte",
    );
    fails_after(
        "genesis_events.wav",
        &|wav| wav[500] ^= 1,
        "events stem is the manifest's events, byte for byte",
    );
    fails_after(
        "genesis_score.csv",
        &|csv| csv.extend_from_slice(b"IV Heart,one more row,x,0.00,y\n"),
        "score is what the record's options compose, byte for byte",
    );
    fails_after(
        "genesis_manifest.json",
        &|json| json.push(b'\n'),
        "manifest is the one the record names",
    );
    let other_seed = |json: &mut Vec<u8>| {
        let text = String::from_utf8(json.clone()).unwrap();
        assert!(text.contains("\"seed\": 4,"));
        *json = text
            .replacen("\"seed\": 4,", "\"seed\": 5,", 1)
            .into_bytes();
    };
    fails_after(
        "genesis_piece.json",
        &other_seed,
        "record and manifest are what the record's options compose",
    );
    assert_eq!(genesis(&["check", out]).0, Some(0)); // every file is back as it was written
    std::fs::remove_file(dir.join("genesis_score.csv")).unwrap();
    let (code, _, stderr) = genesis(&["check", out]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("genesis_score.csv"), "{stderr}");
    std::fs::remove_dir_all(&dir).unwrap();

    // A CSV file that starts with a byte-order mark and has no header line
    // keeps its first sample.
    let rows = "0,1.0\n1,1.2\n2,3.0\n3,2.9\n4,1.1\n5,1.0\n";
    std::fs::write(&csv, format!("\u{feff}{rows}")).unwrap();
    let scores = dir.with_extension("scores");
    let scores_out = scores.to_str().unwrap();
    let trace = ["--ca-trace", csv.to_str().unwrap(), "--ca-time-unit=60"];
    let (code, _, stderr) = genesis(&[&["--score-only", "--out", scores_out], &trace[..]].concat());
    assert_eq!(code, Some(0), "{stderr}");
    let marked = std::fs::read_to_string(scores.join("genesis_score.csv")).unwrap();
    // Five minutes in 120 s: the factor is written with two digits, not rounded to a whole number.
    let span = "II Activation,time compression,0.08 h real,35.50,1 audio second = 2.5 real seconds (x2.5)\n";
    assert!(marked.contains(span), "{marked}");
    std::fs::write(&csv, rows).unwrap();
    genesis(&[&["--score-only", "--out", scores_out], &trace[..]].concat());
    let plain = std::fs::read_to_string(scores.join("genesis_score.csv")).unwrap();
    assert_eq!(marked, plain);
    std::fs::remove_dir_all(&scores).unwrap();
    std::fs::remove_file(&csv).unwrap();
}

#[test]
fn the_tool_explains_itself_and_rejects_bad_arguments() {
    let (code, help, _) = genesis(&["--help"]);
    assert_eq!(code, Some(0));
    for option in [
        "--out",
        "--species",
        "--ca-trace",
        "--ca-time-unit",
        "--activation-seconds",
        "--seed",
        "--sample-rate",
        "--score-only",
        "genesis check",
    ] {
        assert!(help.contains(option), "{option}");
    }
    assert_eq!(
        genesis(&["--version"]).1,
        format!("genesis {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(genesis(&["check", "--help"]), genesis(&["--help"]));
    for bad in [
        &["--tempo", "3"][..],
        &["--seed"],
        &["--seed", "-1"],
        &["--species", "rabbit"],
        &["--heart-seconds", "2"],
        &["--help=yes"],
        &["check"],
        &["check", "no-such-folder-here"],
        &["--ca-trace", "no-such-file.csv"],
        &["--ca-time-unit", "60"], // a time unit without the file it belongs to
        &[""],
        &["--sample-rate", "100"],
        &["--out=", "--score-only"], // no folder: not the current one
        &["--out", "", "--score-only"],
    ] {
        let (code, stdout, stderr) = genesis(bad);
        assert_eq!(code, Some(2), "{bad:?}: {stdout}");
        assert!(stderr.starts_with("genesis: "), "{bad:?}: {stderr}");
    }
    // A message names the argument and what it accepts.
    let message = |args: &[&str]| genesis(args).2;
    assert_eq!(
        message(&["--seed", "4294967296"]),
        "genesis: --seed needs a whole number from 0 to 4294967295, got \"4294967296\"\n"
    );
    assert_eq!(
        message(&["--sample-rate", "44100.0"]),
        "genesis: --sample-rate needs a whole number from 200 to 192000, got \"44100.0\"\n"
    );
    assert_eq!(
        message(&["--heart-seconds=long"]),
        "genesis: --heart-seconds needs a number, got \"long\"\n"
    );
    assert_eq!(
        message(&[""]),
        "genesis: unknown argument \"\" (try --help)\n"
    );
    assert_eq!(
        message(&["--out"]),
        "genesis: --out needs a value (try --help)\n"
    );
    assert_eq!(
        message(&["--out=", "--score-only"]),
        "genesis: --out needs a folder, got \"\"\n"
    );
    // What follows an option and looks like one is the next option, not its
    // value: `--out --score-only` renders nothing into a folder of that
    // name. Joined with `=`, such a value is taken as it is.
    for (name, next) in [
        ("--seed", "--score-only"),
        ("--out", "--score-only"),
        ("--out", "-h"),
    ] {
        let (code, stdout, stderr) = genesis(&[name, next]);
        assert_eq!((code, stdout.as_str()), (Some(2), ""), "{name} {next}");
        assert_eq!(
            stderr,
            format!(
                "genesis: {name} needs a value, got the option {next} (for a value of that name, write {name}={next})\n"
            )
        );
    }
    assert_eq!(
        message(&["--seed=--1"]),
        "genesis: --seed needs a whole number from 0 to 4294967295, got \"--1\"\n"
    );
    // The score alone, without any audio.
    let dir = folder("score");
    let (code, stdout, _) = genesis(&["--score-only", "--out", dir.to_str().unwrap()]);
    assert_eq!((code, stdout.lines().count()), (Some(0), 1));
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .collect();
    assert_eq!(files, ["genesis_score.csv"]);
    std::fs::remove_dir_all(&dir).unwrap();
}
