# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
"""The shared golden vectors, determinism, the artefact check and the error cases, against the Python bindings."""

import hashlib
import json
from importlib import metadata
from pathlib import Path

import fertilization_sonification as fs
import numpy as np
import pytest
from evidence_kernel.vectors import check_dir

ROOT = Path(__file__).resolve().parents[3]
VECTORS = ROOT / "vectors"

# Four movements of 6 s at 2 kHz: quick to render.
SHORT = {
    "approach_seconds": 6,
    "activation_seconds": 6,
    "cleavage_seconds": 6,
    "heart_seconds": 6,
    "sample_rate": 2000,
}


def short(seed=0):
    return fs.compose(SHORT | {"seed": seed})


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def by_name(module):
    """Every public function of `module`, under its own name, returning plain values.

    mix returns a numpy array, which the vectors compare as a list. render returns the manifest, both WAV files
    and the record; the vectors check the manifest and the record's audio block, whose SHA-256s cover the files.
    """

    def rendered(piece):
        out = module.render(piece)
        return {"manifest": out["manifest"], "audio": out["record"]["audio"]}

    impl = {name: fn for name, fn in vars(module).items() if callable(fn) and not name.startswith("_")}
    return impl | {"mix": lambda piece: module.mix(piece).tolist(), "render": rendered}


def test_golden_vectors():
    # 56 cases, the number the README and the claims give: a missing vector file or a dropped case fails here.
    assert check_dir(VECTORS, by_name(fs)) == 56


def test_composing_and_rendering_are_deterministic():
    piece = short(5)
    assert piece == short(5)
    assert json.loads(json.dumps(piece)) == piece
    a, b = fs.render(piece), fs.render(piece)
    assert a == b
    assert sorted(a) == ["manifest", "manifest_json", "record", "stem_wav", "wav"]
    assert isinstance(a["wav"], bytes) and isinstance(a["stem_wav"], bytes) and isinstance(a["manifest_json"], str)
    record, audio = a["record"], a["record"]["audio"]
    assert record["plan"] == piece["plan"] and record["options"] == piece["options"]
    assert record["software"] == {"name": "fertilization-sonification", "version": fs.__version__}
    assert record["schema"] == fs.RECORD_SCHEMA == "genesis-piece/0.1"
    # The hashes are those of the files and of the manifest's text.
    assert audio["sha256"] == sha256(a["wav"])
    assert record["stem_sha256"] == a["manifest"]["audio"]["sha256"] == sha256(a["stem_wav"])
    assert record["manifest_sha256"] == sha256(a["manifest_json"].encode())
    assert a["manifest_json"] == fs.manifest_to_json(a["manifest"]) and json.loads(a["manifest_json"]) == a["manifest"]
    # The movements, the 1.5 s gap after each and the 3 s reverb tail, less one frame.
    assert audio["frames"] == 2000 * (4 * 6 + 4 * 3 // 2 + 3) - 1
    assert len(a["wav"]) == 44 + 4 * audio["frames"]
    samples = fs.mix(piece)
    assert isinstance(samples, np.ndarray) and samples.dtype == np.float64
    assert samples.shape == (2 * audio["frames"],)
    assert np.array_equal(samples, fs.mix(piece))
    # The WAV file holds the mix as 16-bit samples: the dither moves a sample by less than one step
    # and the rounding by at most half a step.
    pcm = np.frombuffer(a["wav"], dtype="<i2", offset=44)
    assert np.abs(pcm / 32767.0 - samples).max() <= 1.5 / 32767.0
    # Another seed is another piece with the same structure.
    other = short(6)
    c = fs.render(other)
    assert c["record"]["audio"]["sha256"] != audio["sha256"] and c["record"]["stem_sha256"] != record["stem_sha256"]
    assert [layer["name"] for layer in other["plan"]["layers"]] == [layer["name"] for layer in piece["plan"]["layers"]]


def test_the_artefacts_check_against_each_other():
    piece = short(2)
    out = fs.render(piece)
    record, manifest, stem, wav = out["record"], out["manifest"], out["stem_wav"], out["wav"]
    manifest_json = out["manifest_json"]
    # Through JSON text, as the genesis tool writes and reads the files.
    assert json.loads(fs.record_to_json(record)) == record and json.loads(manifest_json) == manifest
    assert fs.rebuild(record, manifest) == wav
    report = fs.check(record, manifest_json, stem, wav)
    assert report["pass"] and report["manifest_matches"] and report["mix_reproduces"] and report["composed"]
    assert report["stem"]["events_reproduce"] and report["stem"]["frames_match"]
    assert report["stem"]["wav_reproduces"] is True
    notes = fs.events(piece)
    assert notes == [event for layer in manifest["layers"] for event in layer["events"]]
    assert sum(layer["events"] for layer in report["layers"]) == len(notes) > 0
    assert all(layer["matched"] <= layer["events"] >= layer["matched_alone"] for layer in report["layers"])

    def fails(record, manifest_json, stem, wav):
        report = fs.check(record, manifest_json, stem, wav)
        assert not report["pass"]
        return report

    # A WAV file may be any bytes-like object: its bytes are read.
    for kind in (bytearray, memoryview, lambda data: np.frombuffer(data, dtype=np.uint8)):
        assert fs.check(record, manifest_json, kind(stem), kind(wav)) == report
    # One bit of the full mix flipped.
    flipped = bytearray(wav)
    flipped[1000] ^= 1
    r = fails(record, manifest_json, stem, flipped)
    assert r["manifest_matches"] and r["stem"]["wav_reproduces"] is True and not r["mix_reproduces"]
    # The same manifest written differently: the same events, but not the text the record names.
    r = fails(record, json.dumps(manifest), stem, wav)
    assert not r["manifest_matches"] and r["stem"]["wav_reproduces"] is True and r["mix_reproduces"]
    # Another note in the manifest.
    edited = json.loads(manifest_json)
    edited["layers"][0]["events"][0]["hz"] *= 2.0
    r = fails(record, fs.manifest_to_json(edited), stem, wav)
    assert not r["manifest_matches"] and r["stem"]["wav_reproduces"] is False and not r["mix_reproduces"]
    # Another render setting in the record.
    louder = json.loads(json.dumps(record))
    louder["plan"]["layers"][0]["gain"] *= 1.01
    r = fails(louder, manifest_json, stem, wav)
    assert r["manifest_matches"] and r["stem"]["wav_reproduces"] is True and not r["mix_reproduces"]
    # Another piece's files.
    other = fs.render(short(3))
    assert not fails(record, manifest_json, stem, other["wav"])["mix_reproduces"]
    assert fails(record, manifest_json, other["stem_wav"], wav)["stem"]["wav_reproduces"] is False
    # Other options in the record: composing them does not give this record and manifest.
    for change in ({"seed": 5}, {"species": "mouse"}, {"heart_seconds": 60.0}):
        r = fails(record | {"options": record["options"] | change}, manifest_json, stem, wav)
        assert not r["composed"] and r["manifest_matches"] and r["mix_reproduces"]
    # Another frame count or level in the record's audio block: it no longer describes the full mix.
    for change in ({"frames": 1}, {"peak_dbfs": -30.0}):
        r = fails(record | {"audio": record["audio"] | change}, manifest_json, stem, wav)
        assert not r["mix_reproduces"] and r["composed"] and r["manifest_matches"]
    # The check also runs at 300 Hz, where the onset detector's default step is under one sample.
    low = fs.render(fs.compose(SHORT | {"sample_rate": 300}))
    assert fs.check(low["record"], low["manifest_json"], low["stem_wav"], low["wav"])["pass"]


def test_results_and_defaults():
    piece = fs.compose()
    assert piece == fs.compose({}) == fs.compose(None)
    assert piece["options"] == {
        "species": "human",
        "approach_seconds": 34.0,
        "activation_seconds": 120.0,
        "cleavage_seconds": 75.0,
        "heart_seconds": 70.0,
        "seed": 0,
        "sample_rate": 44100,
    }
    movements = piece["plan"]["movements"]
    assert [m["name"] for m in movements] == ["I Approach", "II Activation", "III Cleavage", "IV Heart"]
    assert [m["start_s"] for m in movements] == [0.0, 35.5, 157.0, 233.5]
    assert piece["info"]["title"] == "Genesis"
    assert piece["info"]["creator"] == fs.CREATOR and piece["info"]["licence"] == fs.LICENCE == "CC-BY-4.0"
    csv = fs.score_csv(piece["score"])
    assert csv.startswith(fs.SCORE_HEADER + "\n") and csv.count("\n") == 1 + len(piece["score"])
    assert len(fs.events(piece)) == sum(len(series["times"]) for series in piece["series"])
    assert (fs.MIN_MOVEMENT_S, fs.MAX_MOVEMENT_S) == (6.0, 600.0)
    assert (fs.MIN_SAMPLE_RATE, fs.MAX_SAMPLE_RATE, fs.MIN_ONSET_GAP_S) == (200, 192000, 0.03)

    # numpy arrays and scalars inside the options are accepted, and whole floats are whole numbers.
    t = 100.0 + 20.0 * np.arange(151)
    values = 0.05 + 0.9 * np.maximum(np.sin((t - 100.0) / 3000.0 * 3.0 * np.pi), 0.0) ** 2
    options = SHORT | {"trace": {"t": t, "values": values}, "seed": np.int64(3), "sample_rate": 2000.0}
    measured = fs.compose(options)
    assert measured["info"]["title"] == "Genesis (measured calcium trace)"
    assert measured["options"]["trace"] == {"t": t.tolist(), "values": values.tolist()}
    assert (measured["options"]["seed"], measured["options"]["sample_rate"]) == (3, 2000)
    assert measured == fs.compose(SHORT | {"trace": {"t": t.tolist(), "values": values.tolist()}, "seed": 3})
    assert fs.compose({"species": "mouse"})["info"]["title"] == "Genesis (mouse egg activation)"

    # A calcium trace from CSV text: the time unit scales the times and the values are normalised.
    trace = fs.trace_from_csv("time_min,ratio\n0,1.0\n1,3.0\n2,2.0\n", 60.0)
    assert sorted(trace) == ["t", "values"] and trace["t"] == [0.0, 60.0, 120.0]
    assert trace["values"][0] == 0.0 and 0.999999 < trace["values"][1] < 1.0
    assert fs.compose(SHORT | {"trace": trace})["plan"]["activation"]["trace"] == trace


def test_errors_name_their_argument():
    out = fs.render(short())
    record, manifest, stem, wav = out["record"], out["manifest"], out["stem_wav"], out["wav"]
    manifest_json = out["manifest_json"]
    # Seventeen hours at 2 kHz: 120 million frames that must not be rendered.
    held = json.loads(json.dumps(short()))
    held["series"][0]["mapping"]["duration_s"] = {"kind": "constant", "value": 60000.0}
    stretched = json.loads(manifest_json)
    stretched["layers"][0]["events"][0]["dur_s"] = 60000.0
    no_length = record | {"plan": record["plan"] | {"movements": []}}
    for call, message in [
        (lambda: fs.compose({"approach_seconds": 5.9}), "approach_seconds must be"),
        (lambda: fs.compose({"heart_seconds": 601}), "heart_seconds must be"),
        (lambda: fs.compose({"sample_rate": 199}), "sample_rate must be"),
        (lambda: fs.compose({"trace": {"t": [0.0, 5.0], "values": [0.1, 1.5]}}), "trace must be"),
        # A whole number that is not one names the option and the range it accepts.
        (lambda: fs.compose({"seed": 1.5}), "options: seed must be a whole number from 0 to 4294967295, got 1.5$"),
        (lambda: fs.compose({"seed": -1}), "options: seed must be a whole number from 0 to 4294967295, got -1$"),
        (
            lambda: fs.compose({"seed": 2**32}),
            "options: seed must be a whole number from 0 to 4294967295, got 4294967296$",
        ),
        (
            lambda: fs.compose({"sample_rate": 44100.5}),
            "options: sample_rate must be a whole number from 200 to 192000, got",
        ),
        # A dict of the wrong shape is reported as such, not as invalid JSON.
        (lambda: fs.compose({"tempo": 120}), "options: unknown field `tempo`, expected one of `species`"),
        (lambda: fs.compose({"species": "rabbit"}), "options: unknown variant `rabbit`"),
        (lambda: fs.compose({"heart_seconds": "70"}), "options: invalid type: string"),
        (lambda: fs.compose([]), 'options: json must be a JSON object, got "an array"$'),
        (lambda: fs.compose("human"), 'options: json must be a JSON object, got "text"$'),
        (lambda: fs.mix({}), "piece: missing field"),
        (lambda: fs.render([]), "piece: json must be a JSON object"),
        (lambda: fs.events(None), "piece: json must be a JSON object"),
        (lambda: fs.rebuild(record | {"schema": "other"}, manifest), "record: schema must be genesis-piece/0.1"),
        (lambda: fs.rebuild(record, manifest | {"schema": "other"}), "manifest: schema must be"),
        (lambda: fs.rebuild(record, list(manifest.values())), "manifest: json must be a JSON object"),
        (lambda: fs.record_to_json({}), "record: missing field"),
        (lambda: fs.manifest_to_json({}), "manifest: .*missing field"),
        (lambda: fs.manifest_to_json([]), "manifest: json must be a JSON object"),
        (lambda: fs.score_csv([{"movement": "I"}]), "rows: missing field `event`"),
        (lambda: fs.score_csv({}), "rows: json must be a JSON array of score rows"),
        (lambda: fs.score_csv([["I", "event", "1 Hz", 1.0, "mapping", []]]), "rows: json must be a JSON object"),
        (lambda: fs.trace_from_csv("0,1\n1,2\n", 0.0), "time_unit_s must be"),
        (lambda: fs.trace_from_csv("t,v\n", 1.0), "text must be"),
        (lambda: fs.check(record, "{", stem, wav), "invalid JSON"),
        (lambda: fs.check(record, "[]", stem, wav), "json must be a JSON object"),
        (lambda: fs.check(record, manifest_json, b"RIFF", wav), "bytes must be a RIFF WAVE file"),
        # A note that would end after the piece is refused before it is played, in a piece and in a manifest.
        (lambda: fs.mix(held), "events must be over, in frames, by the end of the gap after the last movement"),
        (lambda: fs.render(held), "events must be over, in frames, by the end of the gap after the last movement"),
        (lambda: fs.rebuild(record, stretched), "events must be over, in frames, by the end of the gap"),
        (lambda: fs.check(record, fs.manifest_to_json(stretched), stem, wav), "events must be over, in frames"),
        # A record whose plan has no movements cannot be checked.
        (lambda: fs.check(no_length, manifest_json, stem, wav), "movements must be at least one movement"),
    ]:
        with pytest.raises(ValueError, match=f"^{message}"):
            call()
    # NaN and the infinities are not JSON numbers.
    for value in (float("nan"), float("inf")):
        with pytest.raises(ValueError, match="^options: Out of range float values are not JSON compliant"):
            fs.compose({"heart_seconds": value})
    # A manifest of another sample rate is not the record's: an error for rebuild and for check,
    # whichever of the two rates is the higher.
    with pytest.raises(ValueError, match="^sample_rate must be the sample rate of the record's plan"):
        fs.rebuild(record, fs.render(fs.compose(SHORT | {"sample_rate": 1000}))["manifest"])
    for rate in (1000, 4000):
        other = record | {"plan": record["plan"] | {"sample_rate": rate}}
        with pytest.raises(ValueError, match="^sample_rate must be the sample rate of the record's plan, got 2000$"):
            fs.check(other, manifest_json, stem, wav)
    # A record whose own rate cannot be used is an error about that rate, not about the manifest's.
    for rate in (100, 0):
        other = record | {"plan": record["plan"] | {"sample_rate": rate}}
        unusable = f"^sample_rate must be from 200 to 192000 samples per second, got {rate}$"
        with pytest.raises(ValueError, match=unusable):
            fs.check(other, manifest_json, stem, wav)
        with pytest.raises(ValueError, match=unusable):
            fs.rebuild(other, manifest)
    # An argument of the wrong type is a TypeError.
    for call in [
        lambda: fs.check(record, manifest, stem, wav),  # the manifest's text is needed, not the dict
        lambda: fs.trace_from_csv("0,1\n1,2\n", "minutes"),
        lambda: fs.trace_from_csv(b"0,1\n1,2\n", 60.0),
        lambda: fs.compose({}, {}),
    ]:
        with pytest.raises(TypeError):
            call()
    # So is a WAV file that is not bytes-like: its name, nothing, or a list of numbers, whatever the
    # numbers are. The message names the argument and the type.
    for value, kind in [
        ("stem.wav", "str"),
        (None, "NoneType"),
        (list(stem), "list"),
        ([300], "list"),
        ([1.5], "list"),
    ]:
        with pytest.raises(TypeError, match=f"^stem_wav must be a bytes-like object, got {kind}$"):
            fs.check(record, manifest_json, value, wav)
        with pytest.raises(TypeError, match=f"^wav must be a bytes-like object, got {kind}$"):
            fs.check(record, manifest_json, stem, value)

    # So is a value inside a dict that is not JSON-shaped; the message names the argument and the type.
    class Thing:
        pass

    for call, message in [
        (lambda: fs.compose(Thing()), "options: a value of type Thing cannot be read as JSON"),
        (lambda: fs.compose({"seed": {1}}), "options: a value of type set cannot be read as JSON"),
        (lambda: fs.compose({"trace": {"t": b"ab", "values": [0, 1]}}), "options: a value of type bytes cannot"),
        (lambda: fs.mix(set()), "piece: a value of type set cannot be read as JSON"),
        (lambda: fs.score_csv([{1, 2}]), "rows: a value of type set cannot be read as JSON"),
    ]:
        with pytest.raises(TypeError, match=f"^{message}"):
            call()


def test_the_installed_package_ships_its_licence_files():
    files = metadata.files("fertilization-sonification")
    if files is None:
        pytest.skip("the installed package lists no files")
    shipped = {path.name for path in files if "licenses" in path.parts}
    assert {"LICENSE", "NOTICE"} <= shipped
    # The copies the wheel is built from are the repository's own.
    for name in ("LICENSE", "NOTICE"):
        assert (ROOT / "bindings" / "python" / name).read_bytes() == (ROOT / name).read_bytes()
