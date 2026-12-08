# Genesis: fertilization sonification: Python bindings

Python bindings for [fertilization-sonification](https://github.com/chethandvg/fertilization-sonification), built from the Rust core with PyO3 and maturin. The functions have the Rust names. In CI the shared golden vectors check that `compose`, `mix`, `render` and `score_csv` give the results of the reference implementation; this package's own tests check the other functions.

```bash
pip install fertilization-sonification
```

Wheels are published for Linux (x86-64 and arm64, glibc 2.17 or later), macOS (Intel and Apple silicon) and Windows (x86-64), for CPython 3.10 or later. On any other platform or interpreter (PyPy, free-threaded CPython) pip builds the source package, which needs a Rust toolchain; those builds are not tested. The package depends on numpy only.

```python
from pathlib import Path

import fertilization_sonification as fs

# Composing is pure data and takes a few milliseconds. Without options it is the released piece.
piece = fs.compose()
print([m["start_s"] for m in piece["plan"]["movements"]])  # [0.0, 35.5, 157.0, 233.5]
print(len(fs.events(piece)), len(piece["plan"]["layers"]), len(piece["score"]))  # 256 54 67
print(fs.score_csv(piece["score"]).splitlines()[1])
# I Approach,sperm 1 flagellar beat,14.5 Hz (drawn),10.40,flutter 14.5 Hz; pitch 233 Hz (A#3 -3c)

# Rendering is audio. A short, low-rate version renders in well under a second.
brief = {"approach_seconds": 6, "activation_seconds": 6, "cleavage_seconds": 6, "heart_seconds": 6, "sample_rate": 2000}
short = fs.compose(brief)
out = fs.render(short)  # a dict: "manifest", "manifest_json", "stem_wav", "wav" and "record"
print(out["record"]["audio"]["frames"], len(out["wav"]))  # 65999 264040
print(fs.mix(short).shape)  # (131998,): the full mix as float64 samples, interleaved stereo

# The files as the genesis tool writes them. The manifest's text is written as bytes, unchanged:
# the record holds its SHA-256.
Path("genesis.wav").write_bytes(out["wav"])
Path("genesis_events.wav").write_bytes(out["stem_wav"])
Path("genesis_manifest.json").write_bytes(out["manifest_json"].encode())
Path("genesis_piece.json").write_bytes(fs.record_to_json(out["record"]).encode())
Path("genesis_score.csv").write_bytes(fs.score_csv(short["score"]).encode())

# The four artefacts belong together, byte for byte, and are what the record's options compose.
print(fs.check(out["record"], out["manifest_json"], out["stem_wav"], out["wav"])["pass"])  # True

# Your own calcium trace, from CSV text with the time in minutes.
trace = fs.trace_from_csv("time_min,ratio\n0,1.0\n1,3.0\n2,2.0\n3,1.2\n", 60.0)
print(trace["t"])  # [0.0, 60.0, 120.0, 180.0]
print(fs.compose(brief | {"trace": trace})["info"]["title"])  # Genesis (measured calcium trace)
```

**Values.** Options, pieces, manifests, records and reports are plain dicts and lists in the JSON shape of the Rust types (numpy arrays and numpy numbers inside them are accepted). The full mix comes back as a float64 numpy array, WAV files as `bytes`. A WAV file given to `check` may be `bytes` or another bytes-like object (a `bytearray`, a `memoryview`, a numpy `uint8` array); its bytes are read.

**Functions.**

- `compose(options=None)` takes a dict with any of `species` (`"human"` or `"mouse"`), `trace` (`{"t": [...], "values": [...]}`), `approach_seconds`, `activation_seconds`, `cleavage_seconds`, `heart_seconds`, `seed` and `sample_rate`. The missing ones keep their defaults, and a whole float such as `7.0` is accepted for `seed` and `sample_rate`.
- `render(piece)` returns a dict with the fields of the Rust `Rendered`: `manifest`, `manifest_json` (the manifest's text, for the file), `stem_wav`, `wav` and `record`. `mix(piece)` returns the full mix as samples.
- `check(record, manifest_json, stem_wav, wav)` takes the manifest as the text `render` gave. The record holds the SHA-256 of that text, so a manifest file written through a text mode that changes line endings, or written again by another JSON library, no longer matches it. Its report's `composed` says whether the record and the manifest are what `compose` gives for the record's options, and `pass` needs that too.
- `rebuild(record, manifest)` gives the full mix's WAV file again.
- Four methods of the Rust types are functions here: `events(piece)`, `trace_from_csv(text, time_unit_s)`, `manifest_to_json(manifest)` and `record_to_json(record)`.
- The constants are `CREATOR`, `LICENCE`, `MIN_MOVEMENT_S`, `MAX_MOVEMENT_S`, `MIN_SAMPLE_RATE`, `MAX_SAMPLE_RATE`, `MIN_ONSET_GAP_S`, `RECORD_SCHEMA`, `SCORE_HEADER` and `__version__`.

**Errors.** Invalid input raises `ValueError` with the Rust error's message, which names the option or field (`heart_seconds must be a number from 6 to 600, got 2`). When a dict cannot be read as the Rust type, the message starts with the argument's name: ``options: unknown field `tempo`, expected one of …`` or `options: seed must be a whole number from 0 to 4294967295, got 1.5`. A list where a dict is meant is an error, and so is a score row given as a list. A NaN or an infinity inside a dict is a `ValueError` that names the argument. As in Rust, `check` raises `ValueError` for files it cannot check at all: a record whose plan gives the piece no length (its sample rate, movements, gap or reverb decay cannot be used), a manifest at another sample rate than the record's plan, or a manifest with a note that would end after the record's piece. An argument of the wrong type raises `TypeError`: a dict where `check` needs the manifest's text, or a WAV file that is not bytes-like, such as the file's name, `None` or a list of numbers (`stem_wav must be a bytes-like object, got list`). So does a value inside a dict that JSON has no type for (a set, bytes, an object of another class): `options: a value of type set cannot be read as JSON`. Two inputs raise neither `ValueError` nor `TypeError`: a whole number too large for a float given as `time_unit_s` is Python's own `OverflowError`, and a dict nested deeper than the interpreter allows is its `RecursionError`.

**Cost.** Rendering the released piece (308 s at 44.1 kHz) with `render` took 11.2 s, `mix` 9.0 s for an array of 27 million samples (207 MiB), and `check` 13.9 s, in one run each on an AMD Ryzen 7 6800H under Windows.

**Checks.** The same piece gives the same bytes on one build; on another platform the last bits of a sample can differ, and with them a byte of a WAV file. CI runs the tests on Linux and Windows: every golden vector within its tolerance (1e-9; texts and the SHA-256s of four short pieces exactly), determinism, the check of the artefacts against each other, the error cases, and that the installed package ships LICENSE and NOTICE. The full-length piece is not rendered in CI.

**Licence.** Code: PolyForm Noncommercial License 1.0.0 ([LICENSE](https://github.com/chethandvg/fertilization-sonification/blob/main/LICENSE), in the package). Music, audio, scores and manifests: CC BY 4.0 ([text](https://github.com/chethandvg/fertilization-sonification/blob/main/LICENSES/CC-BY-4.0.txt)). The package also has the records of [biological-rhythms-dataset](https://github.com/chethandvg/biological-rhythms-dataset) built in; they are data under CC BY-NC 4.0 ([text](https://github.com/chethandvg/biological-rhythms-dataset/blob/main/LICENSES/CC-BY-NC-4.0.txt), in the package as `LICENSE-CC-BY-NC-4.0.txt`).
