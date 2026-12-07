// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! `genesis`: renders the piece into a folder, or checks a folder it wrote.

use audio_safety_math::{K_WEIGHTING_MIN_SR, integrated_loudness};
use fertilization_sonification::{
    MAX_SAMPLE_RATE, MIN_SAMPLE_RATE, Options, Record, Species, Trace, check, compose, render,
    score_csv,
};
use signal_core::read_wav;
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
genesis: Genesis, a four-movement sonification of the beginning of life.

Nothing here is a recording. Every sound is documented: most translate a
measured or modelled rhythm into sound, and those that carry no data are
labelled as such.

USAGE:
    genesis [OPTIONS]          render the piece into a folder
    genesis check <FOLDER>     check the five files in a folder that genesis wrote

OPTIONS:
    --out <FOLDER>              where to write the files [default: output]
    --species <human|mouse>     whose egg-activation pattern and ciliary beat rate
                                drive movement II [default: human]
    --ca-trace <FILE>           a CSV file (time,value) of a measured calcium trace for movement II
    --ca-time-unit <SECONDS>    seconds per time unit in that file [default: 1]
    --approach-seconds <S>      length of movement I [default: 34]
    --activation-seconds <S>    length of movement II; sets its time compression [default: 120]
    --cleavage-seconds <S>      length of movement III [default: 75]
    --heart-seconds <S>         length of movement IV [default: 70]
    --seed <N>                  seed of every random element, 0 to 4294967295 [default: 0]
    --sample-rate <HZ>          samples per second, 200 to 192000 [default: 44100]
    --score-only                write only the score, without rendering any audio
    -h, --help                  print this help
    -V, --version               print the version

FILES WRITTEN:
    genesis.wav             the full mix (16-bit stereo)
    genesis_events.wav      the notes alone: the events stem the manifest describes
    genesis_manifest.json   the sonification manifest: every note, its data point and claim id
    genesis_piece.json      the options, the render settings and the SHA-256 of the manifest
                            and of both WAV files
    genesis_score.csv       the score: one row per mapped biological event

A value follows its option or is joined to it with = (--seed 7, --seed=7); a
value that looks like an option (--name, -h, -V) must be joined.

Movements are 6 to 600 s long. A measured trace replaces the model's calcium;
the zinc sparks, a model output, are then left out. In the score, a value that
is not a measurement is marked: (model) for a model output, (assumed) for an
assumption of the piece, (drawn) for a random draw and (interpolated) for a
heart rate the dataset interpolates between two measured weekly medians.
";

const WAV: &str = "genesis.wav";
const STEM: &str = "genesis_events.wav";
const MANIFEST: &str = "genesis_manifest.json";
const RECORD: &str = "genesis_piece.json";
const SCORE: &str = "genesis_score.csv";

type Res<T> = Result<T, Box<dyn Error>>;

/// What the command line asks for.
enum Command {
    Render {
        out: PathBuf,
        options: Options,
        trace: Option<(PathBuf, f64)>,
        score_only: bool,
    },
    Check(PathBuf),
    Help,
    Version,
}

/// Prints `text` to standard output. A reader that has gone away (a closed
/// pipe) is not an error: the files are written all the same.
fn say(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn number(name: &str, value: &str) -> Res<f64> {
    value
        .parse()
        .map_err(|_| format!("{name} needs a number, got {value:?}").into())
}

/// A whole number for the option `name`, which accepts `min` to `max`. A
/// number in a `u32` but outside that range is left to `compose` to reject.
fn whole(name: &str, value: &str, min: u32, max: u32) -> Res<u32> {
    value.parse().map_err(|_| {
        format!("{name} needs a whole number from {min} to {max}, got {value:?}").into()
    })
}

/// Reads the command line (without the program's name).
fn parse(args: &[String]) -> Res<Command> {
    if args.first().map(String::as_str) == Some("check") {
        return match &args[1..] {
            [flag] if flag == "-h" || flag == "--help" => Ok(Command::Help),
            [folder] => Ok(Command::Check(folder.into())),
            _ => Err("check needs one folder".into()),
        };
    }
    let (mut out, mut options) = (PathBuf::from("output"), Options::default());
    let (mut file, mut unit, mut score_only) = (None, None, false);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        // An option's value follows it, or is joined to it with `=`. What
        // follows and looks like an option (`--name`, `-h`, `-V`) is the next
        // option, not a value: a negative number is not one.
        let (name, joined) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg.as_str(), None),
        };
        let mut value = || match joined {
            Some(value) => Ok(value.to_owned()),
            None => match rest.next() {
                Some(next) if next.starts_with("--") || next == "-h" || next == "-V" => {
                    Err(format!(
                        "{name} needs a value, got the option {next} (for a value of that name, write {name}={next})"
                    ))
                }
                Some(next) => Ok(next.clone()),
                None => Err(format!("{name} needs a value (try --help)")),
            },
        };
        match name {
            "-h" | "--help" | "-V" | "--version" | "--score-only" if joined.is_some() => {
                return Err(format!("{name} takes no value").into());
            }
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--score-only" => score_only = true,
            "--out" => {
                let folder = value()?;
                if folder.is_empty() {
                    return Err("--out needs a folder, got \"\"".into());
                }
                out = folder.into();
            }
            "--species" => {
                options.species = match value()?.as_str() {
                    "human" => Species::Human,
                    "mouse" => Species::Mouse,
                    other => {
                        return Err(format!("--species is human or mouse, got {other:?}").into());
                    }
                }
            }
            "--ca-trace" => file = Some(PathBuf::from(value()?)),
            "--ca-time-unit" => unit = Some(number(name, &value()?)?),
            "--approach-seconds" => options.approach_seconds = number(name, &value()?)?,
            "--activation-seconds" => options.activation_seconds = number(name, &value()?)?,
            "--cleavage-seconds" => options.cleavage_seconds = number(name, &value()?)?,
            "--heart-seconds" => options.heart_seconds = number(name, &value()?)?,
            "--seed" => options.seed = whole(name, &value()?, 0, u32::MAX)?,
            "--sample-rate" => {
                options.sample_rate = whole(name, &value()?, MIN_SAMPLE_RATE, MAX_SAMPLE_RATE)?;
            }
            _ => return Err(format!("unknown argument {arg:?} (try --help)").into()),
        }
    }
    if unit.is_some() && file.is_none() {
        return Err("--ca-time-unit needs --ca-trace, the file whose time unit it gives".into());
    }
    Ok(Command::Render {
        out,
        options,
        trace: file.map(|f| (f, unit.unwrap_or(1.0))),
        score_only,
    })
}

fn write(folder: &Path, name: &str, bytes: &[u8], what: &str) -> Res<()> {
    let path = folder.join(name);
    fs::write(&path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    say(&format!("wrote {}  ({what})\n", path.display()));
    Ok(())
}

fn read(folder: &Path, name: &str) -> Res<Vec<u8>> {
    let path = folder.join(name);
    fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()).into())
}

/// Composes the piece and writes its files into `out`.
fn run(
    out: &Path,
    mut options: Options,
    trace: Option<(PathBuf, f64)>,
    score_only: bool,
) -> Res<()> {
    if let Some((file, unit)) = trace {
        let text = fs::read_to_string(&file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        options.trace = Some(Trace::from_csv(&text, unit)?);
    }
    let piece = compose(&options)?;
    fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let rows = format!("{} rows", piece.score.len());
    write(out, SCORE, score_csv(&piece.score).as_bytes(), &rows)?;
    if score_only {
        return Ok(());
    }
    let done = render(&piece)?;
    let events = done.manifest.events().count();
    let notes = format!("{} layers, {events} events", done.manifest.layers.len());
    write(out, MANIFEST, done.manifest_json.as_bytes(), &notes)?;
    let stem = format!("the events alone; sha256 {}", done.record.stem_sha256);
    write(out, STEM, &done.stem_wav, &stem)?;
    write(
        out,
        RECORD,
        done.record.to_json()?.as_bytes(),
        "the options, the render settings and the hashes",
    )?;
    let audio = &done.record.audio;
    let sr = done.record.plan.sample_rate;
    let seconds = audio.frames as f64 / f64::from(sr);
    let loudness = if sr >= K_WEIGHTING_MIN_SR {
        let lufs = integrated_loudness(&read_wav(&done.wav)?.samples, &[1.0, 1.0], sr)?;
        format!(", integrated loudness {lufs:.1} LUFS")
    } else {
        String::new()
    };
    let mix = format!(
        "{seconds:.1} s at {sr} Hz; peak {:.2} dBFS, RMS {:.2} dBFS{loudness}; sha256 {}",
        audio.peak_dbfs, audio.rms_dbfs, audio.sha256
    );
    write(out, WAV, &done.wav, &mix)
}

/// Checks the five files in `folder` against each other; true if they pass.
/// The library's `check` compares the record, the manifest and the two WAV
/// files; the score is compared here with the one the record's options compose.
fn verify(folder: &Path) -> Res<bool> {
    let record = Record::from_json(&String::from_utf8(read(folder, RECORD)?)?)?;
    let manifest = String::from_utf8(read(folder, MANIFEST)?)?;
    let score = read(folder, SCORE)?;
    let report = check(
        &record,
        &manifest,
        &read(folder, STEM)?,
        &read(folder, WAV)?,
    )?;
    let score_matches = compose(&record.options)
        .is_ok_and(|piece| score_csv(&piece.score).as_bytes() == score.as_slice());
    let yes = |ok: bool| if ok { "yes" } else { "NO" };
    let events: usize = report.layers.iter().map(|l| l.events).sum();
    let mut lines = vec![
        format!(
            "manifest is the one the record names: {}",
            yes(report.manifest_matches)
        ),
        format!(
            "record and manifest are what the record's options compose: {}",
            yes(report.composed)
        ),
        format!(
            "score is what the record's options compose, byte for byte: {}",
            yes(score_matches)
        ),
        format!(
            "manifest describes its own events: {}",
            yes(report.stem.events_reproduce)
        ),
        format!(
            "events stem is the manifest's events, byte for byte: {}",
            yes(report.stem.frames_match && report.stem.wav_reproduces == Some(true))
        ),
        format!(
            "full mix is the record's settings and the manifest's events, byte for byte: {}",
            yes(report.mix_reproduces)
        ),
        format!(
            "onsets found in the events stem within {} ms: {} of {events} events ({} more inside heartbeat notes, {} unexplained)",
            1e3 * report.stem.tolerance_s,
            report.stem.matched.len(),
            report.stem.within_note.len(),
            report.stem.extra.len()
        ),
        "  in the stem   alone   layer".to_owned(),
    ];
    for layer in &report.layers {
        let (n, alone) = (layer.events, layer.matched_alone);
        let pass = if layer.passes_alone { "pass" } else { "    " };
        lines.push(format!(
            "  {:>4} of {n:<4}  {alone:>4} {pass}  {}",
            layer.matched, layer.name
        ));
    }
    let pass = report.pass && score_matches;
    lines.push(if pass { "PASS" } else { "FAIL" }.to_owned());
    say(&(lines.join("\n") + "\n"));
    Ok(pass)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = parse(&args).and_then(|command| match command {
        Command::Help => {
            say(HELP);
            Ok(true)
        }
        Command::Version => {
            say(&format!("genesis {}\n", env!("CARGO_PKG_VERSION")));
            Ok(true)
        }
        Command::Render {
            out,
            options,
            trace,
            score_only,
        } => run(&out, options, trace, score_only).map(|()| true),
        Command::Check(folder) => verify(&folder),
    });
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("genesis: {e}");
            ExitCode::from(2)
        }
    }
}
