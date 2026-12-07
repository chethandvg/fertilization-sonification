// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! WebAssembly bindings for `fertilization-sonification`. Every function keeps the
//! Rust name, so the golden vectors can call it by name; the methods that are
//! bound become functions (`Piece::events` is `events`, `Trace::from_csv` is
//! `trace_from_csv`, `Manifest::to_json` is `manifest_to_json` and
//! `Record::to_json` is `record_to_json`). Invalid input throws a JS `Error`.
//! Options, pieces, manifests, records and reports are plain objects in the JSON
//! shape of the Rust types (typed arrays inside them are accepted); the full mix
//! comes back as a `Float64Array` and WAV files as `Uint8Array`. `render` returns
//! a plain object with the fields of the Rust `Rendered`: `manifest`,
//! `manifest_json`, `stem_wav`, `wav` and `record`. The seed and the sample rate
//! are ordinary JS numbers inside the options, which must be whole and in range;
//! no function takes an integer argument, so JavaScript never sees a `BigInt` and
//! nothing is truncated. Text arguments must be JS strings, number arguments
//! JS numbers and WAV files `Uint8Array`s. Objects are read through
//! `JSON.stringify`, and a value it would lose is an error wherever it stands,
//! never read as a missing field or as an object without fields: NaN, an
//! infinity, a function, a symbol, a `BigInt`, and an object that is not a
//! plain object, an array or a typed array (a `Map`, a `Set`, a `Promise`, a
//! `DataView` and so on). Only `undefined` is a field left out. Two things
//! follow from reading as `JSON.stringify` does. An object with a `toJSON`
//! method is read as what that method returns (a `Date` as its ISO text, a
//! `URL` as its address), and the rule applies to what it returns. And
//! objects are known by their tag (`Object.prototype.toString`), not by
//! `instanceof`, so those of another realm (an iframe's, a Node `vm`
//! context's) are treated alike; an instance of a class is a plain object
//! unless the class sets `Symbol.toStringTag`, which is then refused under
//! that name, as a module namespace object is (`Module`).
//!
//! A WebAssembly module addresses at most 4 GiB, so the functions that render
//! (`mix`, `render`, `rebuild` and `check`) refuse a piece of more than 32
//! million frames (`max_frames()`) with an error, before any audio is made.
//! The core refuses a note that would end after the piece in the same way, so
//! the limit on the piece is a limit on its notes too.

use fertilization_sonification_rs as imp;
use serde::Serialize;
use std::cell::RefCell;
use std::fmt::Display;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;

/// The most frames a piece may have to be rendered by this build: 32 million,
/// about 12 minutes at 44.1 kHz. A WebAssembly module addresses at most
/// 4 GiB. In the runs the README lists, `render` needed up to 83 bytes of
/// memory a frame and `check` up to 99, so that a piece at this limit took at
/// most three quarters of the 4 GiB; a piece that does not fit would stop the
/// module with a trap in the middle of the render, which no caller can catch
/// cleanly.
const MAX_FRAMES: u64 = 32_000_000;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = JSON, js_name = parse)]
    fn json_parse(text: &str) -> JsValue;
    #[wasm_bindgen(catch, js_namespace = JSON, js_name = stringify)]
    fn json_stringify(value: &JsValue, replacer: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = ArrayBuffer, js_name = isView)]
    fn is_view(value: &JsValue) -> bool;
    #[wasm_bindgen(js_namespace = Array, js_name = from)]
    fn array_from(value: &JsValue) -> JsValue;
    #[wasm_bindgen(js_namespace = Reflect, js_name = set)]
    fn reflect_set(target: &JsValue, key: &str, value: &JsValue) -> bool;
    /// A value's tag, such as `[object Uint8Array]` or `[object Map]`.
    #[wasm_bindgen(catch, js_namespace = ["Object", "prototype", "toString"], js_name = call)]
    fn tag_of(value: &JsValue) -> Result<String, JsValue>;
    /// JavaScript's `Uint8Array`, which a WAV file argument must be.
    type Uint8Array;
    /// The array's bytes. `subarray()` is a view of the whole array and copies
    /// nothing; wasm-bindgen then copies the bytes into the module, once.
    #[wasm_bindgen(method, js_name = subarray)]
    fn bytes(this: &Uint8Array) -> Vec<u8>;
}

/// The built-in kind of an object (`Object`, `Array`, `Uint8Array`, `Map`,
/// `Promise`, …), read from its tag, which is the same in every realm, where
/// `instanceof` knows only the objects of its own. `None` for what is not an
/// object; `object` for one whose tag cannot be read.
fn kind_of(value: &JsValue) -> Option<String> {
    if !value.is_object() {
        return None;
    }
    let tag = tag_of(value).ok();
    let kind = tag
        .as_deref()
        .and_then(|tag| tag.strip_prefix("[object ")?.strip_suffix(']'));
    Some(kind.unwrap_or("object").to_owned())
}

/// A JSON-shaped JS value read by `parse` from its JSON text, which
/// `JSON.stringify` writes (with typed arrays turned into plain arrays). An
/// error names the argument.
///
/// `JSON.stringify` alone would lose what JSON cannot hold. It writes NaN and
/// the infinities as `null`, leaves out a field whose value is a function or
/// a symbol, and writes a `Map`, a `Set`, a `Promise` and most other built-in
/// objects as `{}`, which a reader would take for a missing value or for an
/// object without fields. They are errors here, wherever they stand, and the
/// first one found is reported: a number must be finite, and an object must
/// be a plain object, an array or a typed array (a `DataView` is none: it has
/// no elements). `undefined` is not an error: it is how JavaScript leaves a
/// field out.
///
/// The replacer is given a value after `JSON.stringify` has called its
/// `toJSON` method, if it has one, so such an object is never seen here: what
/// the method returned is, and is read by the same rules (a `Date` arrives as
/// its ISO text). The kind of an object is its tag, so an instance of a class
/// that sets `Symbol.toStringTag` is not a plain object here.
fn read<T, E: Display>(
    name: &str,
    value: &JsValue,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> Result<T, JsError> {
    let unwritable = Rc::new(RefCell::new(None));
    let seen = Rc::clone(&unwritable);
    let plain =
        Closure::<dyn Fn(JsValue, JsValue) -> JsValue>::new(move |_key: JsValue, v: JsValue| {
            let kind = kind_of(&v);
            let typed_array = is_view(&v) && kind.as_deref() != Some("DataView");
            let why = if v.as_f64().is_some_and(|x| !x.is_finite()) {
                Some("NaN and the infinities are not JSON numbers".to_owned())
            } else {
                let other = if v.is_function() || v.is_symbol() || v.is_bigint() {
                    v.js_typeof().as_string()
                } else {
                    kind.filter(|k| !typed_array && k != "Object" && k != "Array")
                };
                other.map(|t| format!("a value of type {t} cannot be read as JSON"))
            };
            if let Some(why) = why {
                seen.borrow_mut().get_or_insert(why);
            }
            if typed_array { array_from(&v) } else { v }
        });
    let text = json_stringify(value, plain.as_ref());
    if let Some(why) = unwritable.take() {
        return Err(JsError::new(&format!("{name}: {why}")));
    }
    let text = text
        .ok()
        .and_then(|s| s.as_string())
        .ok_or_else(|| JsError::new(&format!("{name} must be a JSON value")))?;
    parse(&text).map_err(|e| JsError::new(&format!("{name}: {e}")))
}

/// Refuses a plan whose full mix is longer than `MAX_FRAMES`; the error
/// names the length, the limit and what to change.
fn fits(plan: &imp::Plan) -> Result<(), JsError> {
    let frames = plan.frame_count()?;
    if frames <= MAX_FRAMES {
        return Ok(());
    }
    let limit = "to be rendered in WebAssembly, which addresses at most 4 GiB of memory";
    Err(JsError::new(&format!(
        "piece must be at most {MAX_FRAMES} frames long {limit}, got {frames}: lower sample_rate or shorten the movements"
    )))
}

fn piece_of(value: &JsValue) -> Result<imp::Piece, JsError> {
    read("piece", value, imp::Piece::from_json)
}

fn record_of(value: &JsValue) -> Result<imp::Record, JsError> {
    read("record", value, imp::Record::from_json)
}

fn manifest_of(value: &JsValue) -> Result<imp::Manifest, JsError> {
    read("manifest", value, imp::manifest_from_json)
}

/// A text argument. Anything but a JS string is an error that names the argument:
/// wasm-bindgen's own string parameters do not check the type.
fn text_of(name: &str, value: &JsValue) -> Result<String, JsError> {
    value
        .as_string()
        .ok_or_else(|| JsError::new(&format!("{name} must be a string")))
}

/// A WAV file argument. Anything but a `Uint8Array` (a Node `Buffer` is one,
/// and so is a `Uint8Array` of another realm) is an error that names the
/// argument: wasm-bindgen's own byte parameters read `undefined` as a
/// `TypeError` without a name, an `ArrayBuffer` as no bytes at all, and an
/// array of numbers as one byte each.
fn wav_of(name: &str, value: &JsValue) -> Result<Vec<u8>, JsError> {
    if is_view(value) && kind_of(value).as_deref() == Some("Uint8Array") {
        Ok(value.unchecked_ref::<Uint8Array>().bytes())
    } else {
        Err(JsError::new(&format!("{name} must be a Uint8Array")))
    }
}

/// A number argument. Anything but a JS number is an error that names the
/// argument: wasm-bindgen's own number parameters turn text into a number.
fn number_of(name: &str, value: &JsValue) -> Result<f64, JsError> {
    value
        .as_f64()
        .ok_or_else(|| JsError::new(&format!("{name} must be a number")))
}

/// A Rust value as plain JS objects and arrays, through `JSON.parse`.
fn to_js(value: &impl Serialize) -> Result<JsValue, JsError> {
    Ok(json_parse(&serde_json::to_string(value)?))
}

/// The most frames (samples per channel) a piece may have for `mix`, `render`, `rebuild` and `check` to render it in WebAssembly, whose memory ends at 4 GiB. A piece's `plan` gives its length: the last movement's `start_s` and `duration_s`, the master's `gap_s` and `reverb_t60_s`, times the sample rate.
#[wasm_bindgen]
pub fn max_frames() -> f64 {
    MAX_FRAMES as f64
}

/// The crate version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// The piece as data, from an options object (missing options keep their defaults; `undefined` or `null` is the released piece): its notes as data series, its render settings and its score. No audio is made.
#[wasm_bindgen]
pub fn compose(
    #[wasm_bindgen(unchecked_optional_param_type = "any")] options: &JsValue,
) -> Result<JsValue, JsError> {
    let options = if options.is_undefined() || options.is_null() {
        imp::Options::default()
    } else {
        read("options", options, imp::Options::from_json)?
    };
    to_js(&imp::compose(&options)?)
}

/// Every note of the piece as an event object, in the order they are rendered.
#[wasm_bindgen]
pub fn events(piece: &JsValue) -> Result<JsValue, JsError> {
    to_js(&piece_of(piece)?.events()?)
}

/// The full mix of the piece as an interleaved stereo `Float64Array` (l0, r0, l1, r1, …).
#[wasm_bindgen]
pub fn mix(piece: &JsValue) -> Result<Vec<f64>, JsError> {
    let piece = piece_of(piece)?;
    fits(&piece.plan)?;
    Ok(imp::mix(&piece)?)
}

/// Renders the piece: an object with the manifest of its notes (`manifest`), the manifest's JSON text, whose SHA-256 the record holds (`manifest_json`), the notes alone as a WAV file (`stem_wav`, a `Uint8Array`), the full mix as a WAV file (`wav`, a `Uint8Array`) and the record that ties them together (`record`).
#[wasm_bindgen]
pub fn render(piece: &JsValue) -> Result<JsValue, JsError> {
    let piece = piece_of(piece)?;
    fits(&piece.plan)?;
    let out = imp::render(&piece)?;
    let rendered = json_parse("{}");
    reflect_set(&rendered, "manifest", &to_js(&out.manifest)?);
    reflect_set(&rendered, "manifest_json", &out.manifest_json.into());
    reflect_set(&rendered, "stem_wav", &out.stem_wav.into());
    reflect_set(&rendered, "wav", &out.wav.into());
    reflect_set(&rendered, "record", &to_js(&out.record)?);
    Ok(rendered)
}

/// The full mix rendered again from a record and its manifest, as the WAV file (`Uint8Array`) `render` writes.
#[wasm_bindgen]
pub fn rebuild(record: &JsValue, manifest: &JsValue) -> Result<Vec<u8>, JsError> {
    let record = record_of(record)?;
    fits(&record.plan)?;
    Ok(imp::rebuild(&record, &manifest_of(manifest)?)?)
}

/// Checks a rendered piece's four artefacts against each other and against the record's options: the record, the manifest's JSON text (`render`'s `manifest_json`), the events stem and the full mix (`Uint8Array`s). Returns the report; its `pass` says whether they belong together and are what the record's options compose.
#[wasm_bindgen]
pub fn check(
    record: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "string")] manifest_json: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] stem_wav: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] wav: &JsValue,
) -> Result<JsValue, JsError> {
    let manifest_json = text_of("manifest_json", manifest_json)?;
    let record = record_of(record)?;
    fits(&record.plan)?;
    let (stem_wav, wav) = (wav_of("stem_wav", stem_wav)?, wav_of("wav", wav)?);
    to_js(&imp::check(&record, &manifest_json, &stem_wav, &wav)?)
}

/// The score rows as CSV text: the header, then one line per row with the audio time to two decimals.
#[wasm_bindgen]
pub fn score_csv(rows: &JsValue) -> Result<String, JsError> {
    Ok(imp::score_csv(&read("rows", rows, imp::score_from_json)?))
}

/// A calcium trace for the options, from CSV text with the time in the first column and the value in the second; `time_unit_s` is the number of seconds per time unit. Returns `{t, values}`, the values normalised.
#[wasm_bindgen]
pub fn trace_from_csv(
    #[wasm_bindgen(unchecked_param_type = "string")] text: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "number")] time_unit_s: &JsValue,
) -> Result<JsValue, JsError> {
    let text = text_of("text", text)?;
    let time_unit_s = number_of("time_unit_s", time_unit_s)?;
    to_js(&imp::Trace::from_csv(&text, time_unit_s)?)
}

/// A manifest as the JSON text `render` writes (its `manifest_json`), whose SHA-256 is the record's `manifest_sha256`.
#[wasm_bindgen]
pub fn manifest_to_json(manifest: &JsValue) -> Result<String, JsError> {
    Ok(manifest_of(manifest)?.to_json()?)
}

/// The record as pretty-printed JSON text, as the genesis tool writes it.
#[wasm_bindgen]
pub fn record_to_json(record: &JsValue) -> Result<String, JsError> {
    Ok(record_of(record)?.to_json()?)
}
