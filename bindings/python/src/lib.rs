// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Python bindings for `fertilization-sonification`. Every function keeps the Rust
//! name and argument order, so the golden vectors can call it by name; the methods
//! that are bound become functions (`Piece::events` is `events`, `Trace::from_csv`
//! is `trace_from_csv`, `Manifest::to_json` is `manifest_to_json` and
//! `Record::to_json` is `record_to_json`). Options, pieces, manifests, records and
//! reports are plain dicts and lists in the JSON shape of the Rust types (numpy
//! arrays inside them are accepted); the full mix comes back as a float64 numpy
//! array and WAV files as `bytes`. `render` returns a dict with the fields of the
//! Rust `Rendered`: `manifest`, `manifest_json`, `stem_wav`, `wav` and `record`.
//! A WAV file given to `check` is `bytes` or another bytes-like object (a
//! `bytearray`, a `memoryview`, a numpy `uint8` array).
//! Invalid input raises `ValueError`; an argument of the wrong type (a list of
//! numbers where a WAV file is meant among them), or a value inside a dict
//! that Python's `json` cannot write (a set, bytes, an object of another
//! class), raises `TypeError`.

use pyo3::prelude::*;

#[pymodule]
mod fertilization_sonification {
    use fertilization_sonification_rs as imp;
    use numpy::{IntoPyArray, PyArray1};
    use pyo3::exceptions::{PyTypeError, PyValueError};
    use pyo3::prelude::*;
    use pyo3::types::{PyBytes, PyCFunction, PyDict, PyMemoryView, PyTuple};
    use serde::Serialize;
    use std::fmt::Display;

    fn ok<T>(r: imp::Result<T>) -> PyResult<T> {
        r.map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// What Python's `json` is told to do with a value it cannot write itself:
    /// a numpy array or number is written as its `tolist()`, and anything else
    /// (a set, bytes, an object of another class) is a `TypeError` that names
    /// the argument and the type.
    fn plain<'py>(py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyCFunction>> {
        let name = name.to_owned();
        let default = move |args: &Bound<'_, PyTuple>,
                            _: Option<&Bound<'_, PyDict>>|
              -> PyResult<Py<PyAny>> {
            let value = args.get_item(0)?;
            match value.getattr("tolist") {
                Ok(tolist) => Ok(tolist.call0()?.unbind()),
                Err(_) => Err(PyTypeError::new_err(format!(
                    "{name}: a value of type {} cannot be read as JSON",
                    value.get_type().name()?
                ))),
            }
        };
        PyCFunction::new_closure(py, None, None, default)
    }

    /// A JSON-shaped Python value (dicts, lists, numbers, strings, `None`, numpy
    /// arrays and scalars) read by `parse` from its JSON text, which Python's
    /// `json` writes. An error names the argument: a `ValueError` for a value
    /// JSON has no number for (NaN, an infinity) and for text `parse` rejects,
    /// a `TypeError` for a value of a type JSON does not have.
    fn read<T, E: Display>(
        name: &str,
        value: &Bound<'_, PyAny>,
        parse: impl FnOnce(&str) -> Result<T, E>,
    ) -> PyResult<T> {
        let py = value.py();
        let kwargs = PyDict::new(py);
        kwargs.set_item("default", plain(py, name)?)?;
        kwargs.set_item("allow_nan", false)?;
        let text: String = py
            .import("json")?
            .call_method("dumps", (value,), Some(&kwargs))
            .map_err(|e| {
                if e.is_instance_of::<PyValueError>(py) {
                    PyValueError::new_err(format!("{name}: {}", e.value(py)))
                } else {
                    e
                }
            })?
            .extract()?;
        parse(&text).map_err(|e| PyValueError::new_err(format!("{name}: {e}")))
    }

    fn piece_of(value: &Bound<'_, PyAny>) -> PyResult<imp::Piece> {
        read("piece", value, imp::Piece::from_json)
    }

    fn record_of(value: &Bound<'_, PyAny>) -> PyResult<imp::Record> {
        read("record", value, imp::Record::from_json)
    }

    fn manifest_of(value: &Bound<'_, PyAny>) -> PyResult<imp::Manifest> {
        read("manifest", value, imp::manifest_from_json)
    }

    /// A Rust value as plain Python dicts and lists, through Python's `json`.
    fn to_py<'py>(py: Python<'py>, value: &impl Serialize) -> PyResult<Bound<'py, PyAny>> {
        let text =
            serde_json::to_string(value).map_err(|e| PyValueError::new_err(e.to_string()))?;
        py.import("json")?.call_method1("loads", (text,))
    }

    /// A WAV file argument as `bytes`: `bytes` itself, or the bytes of another
    /// bytes-like object (a `bytearray`, a `memoryview`, a numpy `uint8` array),
    /// which Python's `memoryview` reads. Anything else, a list of numbers
    /// among them, is a `TypeError` that names the argument and the type.
    fn bytes_of<'py>(name: &str, value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyBytes>> {
        if let Ok(bytes) = value.cast::<PyBytes>() {
            return Ok(bytes.clone());
        }
        let Ok(view) = PyMemoryView::from(value) else {
            return Err(PyTypeError::new_err(format!(
                "{name} must be a bytes-like object, got {}",
                value.get_type().name()?
            )));
        };
        Ok(view.call_method0("tobytes")?.cast_into()?)
    }

    #[pymodule_init]
    fn init(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add("__version__", env!("CARGO_PKG_VERSION"))?;
        m.add("CREATOR", imp::CREATOR)?;
        m.add("LICENCE", imp::LICENCE)?;
        m.add("MIN_MOVEMENT_S", imp::MIN_MOVEMENT_S)?;
        m.add("MAX_MOVEMENT_S", imp::MAX_MOVEMENT_S)?;
        m.add("MIN_SAMPLE_RATE", imp::MIN_SAMPLE_RATE)?;
        m.add("MAX_SAMPLE_RATE", imp::MAX_SAMPLE_RATE)?;
        m.add("MIN_ONSET_GAP_S", imp::MIN_ONSET_GAP_S)?;
        m.add("RECORD_SCHEMA", imp::RECORD_SCHEMA)?;
        m.add("SCORE_HEADER", imp::SCORE_HEADER)
    }

    /// The piece as data, from an options dict (missing options keep their defaults; no dict is the released piece): its notes as data series, its render settings and its score. No audio is made.
    #[pyfunction]
    #[pyo3(signature = (options = None))]
    fn compose<'py>(
        py: Python<'py>,
        options: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let options = match options {
            Some(o) => read("options", o, imp::Options::from_json)?,
            None => imp::Options::default(),
        };
        to_py(py, &ok(imp::compose(&options))?)
    }

    /// Every note of the piece as an event dict, in the order they are rendered.
    #[pyfunction]
    fn events<'py>(py: Python<'py>, piece: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &ok(piece_of(piece)?.events())?)
    }

    /// The full mix of the piece as an interleaved stereo buffer (l0, r0, l1, r1, ...).
    #[pyfunction]
    fn mix<'py>(py: Python<'py>, piece: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyArray1<f64>>> {
        Ok(ok(imp::mix(&piece_of(piece)?))?.into_pyarray(py))
    }

    /// Renders the piece: a dict with the manifest of its notes ("manifest"), the manifest's JSON text, whose SHA-256 the record holds ("manifest_json"), the notes alone as a WAV file ("stem_wav", bytes), the full mix as a WAV file ("wav", bytes) and the record that ties them together ("record").
    #[pyfunction]
    fn render<'py>(py: Python<'py>, piece: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
        let out = ok(imp::render(&piece_of(piece)?))?;
        let rendered = PyDict::new(py);
        rendered.set_item("manifest", to_py(py, &out.manifest)?)?;
        rendered.set_item("manifest_json", out.manifest_json)?;
        rendered.set_item("stem_wav", PyBytes::new(py, &out.stem_wav))?;
        rendered.set_item("wav", PyBytes::new(py, &out.wav))?;
        rendered.set_item("record", to_py(py, &out.record)?)?;
        Ok(rendered)
    }

    /// The full mix rendered again from a record and its manifest, as the WAV file (bytes) render writes.
    #[pyfunction]
    fn rebuild<'py>(
        py: Python<'py>,
        record: &Bound<'py, PyAny>,
        manifest: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let wav = ok(imp::rebuild(&record_of(record)?, &manifest_of(manifest)?))?;
        Ok(PyBytes::new(py, &wav))
    }

    /// Checks a rendered piece's four artefacts against each other and against the record's options: the record, the manifest's JSON text (render's "manifest_json"), the events stem and the full mix (bytes, or another bytes-like object). Returns the report as a dict; its "pass" says whether they belong together and are what the record's options compose.
    #[pyfunction]
    fn check<'py>(
        py: Python<'py>,
        record: &Bound<'py, PyAny>,
        manifest_json: &str,
        stem_wav: &Bound<'py, PyAny>,
        wav: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let record = record_of(record)?;
        let (stem_wav, wav) = (bytes_of("stem_wav", stem_wav)?, bytes_of("wav", wav)?);
        let report = imp::check(&record, manifest_json, stem_wav.as_bytes(), wav.as_bytes());
        to_py(py, &ok(report)?)
    }

    /// The score rows as CSV text: the header, then one line per row with the audio time to two decimals.
    #[pyfunction]
    fn score_csv(rows: &Bound<'_, PyAny>) -> PyResult<String> {
        Ok(imp::score_csv(&read("rows", rows, imp::score_from_json)?))
    }

    /// A calcium trace for the options, from CSV text with the time in the first column and the value in the second; time_unit_s is the number of seconds per time unit. Returns {"t": [...], "values": [...]}, the values normalised.
    #[pyfunction]
    fn trace_from_csv<'py>(
        py: Python<'py>,
        text: &str,
        time_unit_s: f64,
    ) -> PyResult<Bound<'py, PyAny>> {
        to_py(py, &ok(imp::Trace::from_csv(text, time_unit_s))?)
    }

    /// A manifest as the JSON text render writes (its "manifest_json"), whose SHA-256 is the record's manifest_sha256.
    #[pyfunction]
    fn manifest_to_json(manifest: &Bound<'_, PyAny>) -> PyResult<String> {
        ok(manifest_of(manifest)?.to_json().map_err(Into::into))
    }

    /// The record as pretty-printed JSON text, as the genesis tool writes it.
    #[pyfunction]
    fn record_to_json(record: &Bound<'_, PyAny>) -> PyResult<String> {
        ok(record_of(record)?.to_json())
    }
}
