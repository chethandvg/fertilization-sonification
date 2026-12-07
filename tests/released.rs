// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The released piece (human, seed 0, movements of 34, 120, 75 and 70 s): how
//! far the timing of its notes can be recovered from their sound alone.
//!
//! The default test renders the notes only, at 8 kHz, so that it is quick in a
//! debug build. The test of the whole piece at 44.1 kHz is ignored by default:
//! run it with `cargo test --release --test released -- --ignored --nocapture`.

use fertilization_sonification::{MIN_ONSET_GAP_S, Options, check, compose, render};
use sonification_core::{
    DEFAULT_TOLERANCE_S, Manifest, OnsetParams, RenderSettings, Verification, verify, verify_wav,
    write_manifest,
};

fn onsets() -> OnsetParams {
    OnsetParams {
        min_gap_s: MIN_ONSET_GAP_S,
        ..OnsetParams::default()
    }
}

/// sonification-core's `verify` of one layer of `manifest`, rendered alone.
fn alone(manifest: &Manifest, layer: usize) -> Verification {
    let mut one = manifest.clone();
    one.layers = vec![manifest.layers[layer].clone()];
    let notes = sonification_core::render(&one.layers[0].events, &manifest.settings()).unwrap();
    verify(&one, &notes, DEFAULT_TOLERANCE_S, &onsets()).unwrap()
}

/// The notes of the released piece, at 8 kHz. The events stem is, byte for
/// byte, what the manifest's events render to. Each layer of notes rendered
/// alone passes the onset round trip (every note found within 2 ms, nothing
/// else found), except the zinc spark's burst of overlapping chimes. With all
/// layers sounding together the detector cannot find every note, so the round
/// trip of the whole stem is not claimed; the cell-stage chimes and the
/// heartbeats, which sound over nothing else, are all found there too.
#[test]
fn the_released_notes_pass_the_round_trip_layer_by_layer() {
    let options = Options {
        sample_rate: 8000,
        ..Options::default()
    };
    let piece = compose(&options).unwrap();
    let settings = RenderSettings {
        sample_rate: 8000,
        seed: 0,
    };
    let (manifest, stem) = write_manifest(&piece.info, &piece.series, &settings).unwrap();
    let whole = verify_wav(&manifest, &stem, DEFAULT_TOLERANCE_S, &onsets()).unwrap();
    assert!(whole.events_reproduce && whole.frames_match);
    assert_eq!(whole.wav_reproduces, Some(true));
    assert_eq!(manifest.events().count(), 256);
    assert!(!whole.pass && !whole.missing.is_empty());

    let in_stem = |i: usize| whole.matched.iter().filter(|m| m.layer == i).count();
    let mut worst: f64 = 0.0;
    for (i, layer) in manifest.layers.iter().enumerate() {
        let report = alone(&manifest, i);
        let passes = report.missing.is_empty() && report.extra.is_empty();
        let (events, name) = (layer.events.len(), layer.name.as_str());
        eprintln!(
            "{:>4} of {events:<4} in the stem, {:>4} alone  {name}",
            in_stem(i),
            report.matched.len()
        );
        if name.starts_with("zinc spark ") && name != "zinc spark bell" {
            assert!(!passes, "{name}");
            continue;
        }
        assert!(
            passes,
            "{name}: {:?} missing, {:?} extra",
            report.missing, report.extra
        );
        worst = worst.max(report.max_audio_error_s);
        // The data's own times come back from the sound: within the speed-up times 2 ms.
        let speedup = layer.mapping.time.speedup;
        assert!(report.max_real_error_s <= speedup * DEFAULT_TOLERANCE_S * (1.0 + 1e-9));
        if name.ends_with("-cell stage") || name == "embryo heartbeat" {
            assert_eq!(in_stem(i), events, "{name}");
        }
    }
    eprintln!(
        "largest onset error of a layer alone: {:.3} ms",
        1e3 * worst
    );
    assert!(worst <= DEFAULT_TOLERANCE_S);
    // Without the shorter gap between onsets, the fast heartbeats are not all told apart.
    let hearts = manifest.layers.len() - 1;
    let mut one = manifest.clone();
    one.layers = vec![manifest.layers[hearts].clone()];
    let notes = sonification_core::render(&one.layers[0].events, &settings).unwrap();
    let default = verify(&one, &notes, DEFAULT_TOLERANCE_S, &OnsetParams::default()).unwrap();
    assert!(!default.missing.is_empty());
}

/// The whole released piece at 44.1 kHz, rendered and checked. Ignored by
/// default: it takes about half a minute in a release build and much longer
/// in a debug build. The README's numbers for the piece come from this test,
/// which asserts the onset counts the README's table gives. They were
/// measured on Windows (x86-64); a build whose `sin`, `exp` or `pow` differ in
/// their last bits could find another onset, and would then fail here.
#[test]
#[ignore = "the full-length render; run in a release build with -- --ignored"]
fn the_released_piece_renders_and_checks() {
    let start = std::time::Instant::now();
    let piece = compose(&Options::default()).unwrap();
    let composed = start.elapsed();
    let out = render(&piece).unwrap();
    let rendered = start.elapsed() - composed;
    let audio = &out.record.audio;
    eprintln!(
        "composed in {composed:.1?}, rendered in {rendered:.1?}: {} frames ({:.3} s), peak {:.3} dBFS, RMS {:.3} dBFS",
        audio.frames,
        audio.frames as f64 / 44_100.0,
        audio.peak_dbfs,
        audio.rms_dbfs
    );
    eprintln!(
        "files: full mix {} bytes, events stem {} bytes, manifest {} bytes, record {} bytes",
        out.wav.len(),
        out.stem_wav.len(),
        out.manifest_json.len(),
        out.record.to_json().unwrap().len()
    );
    eprintln!(
        "SHA-256 on this build: full mix {}, events stem {}",
        audio.sha256, out.record.stem_sha256
    );
    // 34 + 120 + 75 + 70 s, four gaps of 1.5 s and the reverb's 3 s tail, less one frame.
    assert_eq!(audio.frames, 44_100 * 308 - 1);
    assert!((audio.peak_dbfs + 1.0).abs() < 1e-9 && audio.rms_dbfs < -18.0);
    assert_eq!(
        (out.manifest.layers.len(), out.manifest.events().count()),
        (20, 256)
    );

    let report = check(&out.record, &out.manifest_json, &out.stem_wav, &out.wav).unwrap();
    eprintln!("checked in {:.1?}", start.elapsed() - composed - rendered);
    assert!(report.pass && report.manifest_matches && report.mix_reproduces && report.composed);
    assert_eq!(report.stem.wav_reproduces, Some(true));
    eprintln!(
        "onsets in the stem: {} of 256 matched, {} extra, {} inside heartbeat notes",
        report.stem.matched.len(),
        report.stem.extra.len(),
        report.stem.within_note.len()
    );
    for layer in &report.layers {
        eprintln!(
            "{:>4} of {:<4} in the stem, {:>4} alone {}  {}",
            layer.matched,
            layer.events,
            layer.matched_alone,
            if layer.passes_alone { "pass" } else { "    " },
            layer.name
        );
        let burst = layer.name.starts_with("zinc spark ") && layer.name != "zinc spark bell";
        assert_eq!(layer.passes_alone, !burst, "{}", layer.name);
        if layer.name.ends_with("-cell stage") || layer.name == "embryo heartbeat" {
            assert_eq!(layer.matched, layer.events, "{}", layer.name);
        }
    }
    assert!(
        !report.stem.pass,
        "the whole stem is not expected to pass the onset round trip"
    );
    // The counts of the README's table, layer by layer: (events, found in the
    // stem, found when the layer is rendered alone).
    let found: Vec<_> = report
        .layers
        .iter()
        .map(|l| (l.events, l.matched, l.matched_alone))
        .collect();
    let mut table = vec![
        (21, 12, 21), // calcium mallets
        (5, 0, 5),    // hour ticks
        (33, 1, 2),   // the zinc spark's chime burst
        (1, 0, 1),    // the bell
    ];
    table.extend([(1, 0, 1); 5]); // the five held voices
    table.extend([(1, 1, 1); 10]); // the ten cell-stage chimes
    table.push((181, 181, 181)); // the embryo's heartbeats
    assert_eq!(found, table);
    let stem = &report.stem;
    assert_eq!(
        (stem.matched.len(), stem.extra.len(), stem.within_note.len()),
        (204, 1, 181)
    );
}
