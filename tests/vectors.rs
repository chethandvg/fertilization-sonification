// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Golden-vector tests. The Python and WebAssembly bindings check the same
//! `vectors/*.json` cases, so all three implementations give the same answers.

use fertilization_sonification::{
    Options, Piece, compose, mix, render, score_csv, score_from_json,
};
use golden_vectors::Outcome;
use serde_json::{Value, json};
use std::error::Error;

type Res = Result<Value, Box<dyn Error>>;

/// Runs the crate's function `name`; `None` if there is no such function.
/// Argument 0 goes through the crate's own JSON readers, as the bindings read
/// dicts and objects, so an array where an object is meant is an error here too.
fn call(name: &str, a: &[Value]) -> Option<Res> {
    let run = |f: &dyn Fn(&str) -> Res| Some(f(&a[0].to_string()));
    match name {
        "compose" => run(&|text| Ok(serde_json::to_value(compose(&Options::from_json(text)?)?)?)),
        "mix" => run(&|text| Ok(json!(mix(&Piece::from_json(text)?)?))),
        // `render` also returns the two WAV files; the manifest's SHA-256 covers
        // the events stem and the audio record's SHA-256 covers the full mix.
        "render" => run(&|text| {
            let out = render(&Piece::from_json(text)?)?;
            Ok(json!({"manifest": out.manifest, "audio": out.record.audio}))
        }),
        "score_csv" => run(&|text| Ok(json!(score_csv(&score_from_json(text)?)))),
        _ => None,
    }
}

/// Maps each vector's `fn` name to this crate's implementation.
fn dispatch(name: &str, args: &[Value]) -> Outcome {
    call(name, args).map_or_else(|| Outcome::unknown(name, args), Outcome::from)
}

#[test]
fn golden_vectors() {
    let checked =
        golden_vectors::check_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors"), dispatch);
    // The number the README, the claims and vectors/README.md give: a vector
    // file that is missing, or a case dropped when they are generated again,
    // fails here.
    assert_eq!(checked, 56);
}
