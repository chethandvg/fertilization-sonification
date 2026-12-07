// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// The shared golden vectors, determinism, the artefact check and the error cases, against the WebAssembly build.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";
import vm from "node:vm";
import { checkDir } from "golden-vectors";

const impl = createRequire(import.meta.url)("../pkg/node/fertilization_sonification_wasm.js");

const sha256 = (data) => createHash("sha256").update(data).digest("hex");
// Four movements of 6 s at 2 kHz: quick to render.
const brief = { approach_seconds: 6, activation_seconds: 6, cleavage_seconds: 6, heart_seconds: 6, sample_rate: 2000 };
const short = (seed = 0) => impl.compose({ ...brief, seed });

test("golden vectors", () => {
  // render returns the manifest, both WAV files and the record; the vectors check the manifest and the
  // record's audio block, whose SHA-256s cover the files.
  const render = (piece) => {
    const out = impl.render(piece);
    return { manifest: out.manifest, audio: out.record.audio };
  };
  // 56 cases, the number the README and the claims give: a missing vector file or a dropped case fails here.
  assert.equal(checkDir(new URL("../../../vectors/", import.meta.url), { ...impl, render }), 56);
});

test("composing and rendering are deterministic", () => {
  const piece = short(5);
  assert.deepEqual(piece, short(5));
  assert.deepEqual(JSON.parse(JSON.stringify(piece)), piece);
  const [a, b] = [impl.render(piece), impl.render(piece)];
  assert.deepEqual(a, b);
  assert.deepEqual(Object.keys(a), ["manifest", "manifest_json", "stem_wav", "wav", "record"]);
  assert.ok(a.wav instanceof Uint8Array && a.stem_wav instanceof Uint8Array && typeof a.manifest_json === "string");
  const { record } = a;
  assert.deepEqual(record.plan, piece.plan);
  assert.deepEqual(record.software, { name: "fertilization-sonification", version: impl.version() });
  // The hashes are those of the files and of the manifest's text.
  assert.equal(record.audio.sha256, sha256(a.wav));
  assert.equal(record.stem_sha256, sha256(a.stem_wav));
  assert.equal(record.stem_sha256, a.manifest.audio.sha256);
  assert.equal(record.manifest_sha256, sha256(a.manifest_json));
  assert.equal(a.manifest_json, impl.manifest_to_json(a.manifest));
  assert.deepEqual(JSON.parse(a.manifest_json), a.manifest);
  // The movements, the 1.5 s gap after each and the 3 s reverb tail, less one frame.
  assert.equal(record.audio.frames, 2000 * (4 * 6 + 4 * 1.5 + 3) - 1);
  assert.equal(a.wav.length, 44 + 4 * record.audio.frames);
  const samples = impl.mix(piece);
  assert.ok(samples instanceof Float64Array && samples.length === 2 * record.audio.frames);
  assert.deepEqual(samples, impl.mix(piece));
  // The WAV file holds the mix as 16-bit samples: the dither moves a sample by less than one step
  // and the rounding by at most half a step.
  const pcm = new Int16Array(a.wav.buffer, a.wav.byteOffset + 44, samples.length);
  assert.ok(samples.every((x, i) => Math.abs(pcm[i] / 32767 - x) <= 1.5 / 32767));
  // Another seed is another piece with the same structure.
  const other = short(6);
  const c = impl.render(other);
  assert.notEqual(c.record.audio.sha256, record.audio.sha256);
  assert.notEqual(c.record.stem_sha256, record.stem_sha256);
  assert.deepEqual(
    other.plan.layers.map((layer) => layer.name),
    piece.plan.layers.map((layer) => layer.name),
  );
});

test("the artefacts check against each other, and a changed one fails", () => {
  const piece = short(2);
  const { record, manifest, manifest_json: manifestJson, stem_wav: stem, wav } = impl.render(piece);
  // Through JSON text, as the genesis tool writes and reads the files.
  assert.deepEqual(JSON.parse(impl.record_to_json(record)), record);
  assert.deepEqual(JSON.parse(manifestJson), manifest);
  assert.deepEqual(impl.rebuild(record, manifest), wav);
  const report = impl.check(record, manifestJson, stem, wav);
  assert.ok(report.pass && report.manifest_matches && report.mix_reproduces && report.composed);
  assert.ok(report.stem.events_reproduce && report.stem.frames_match && report.stem.wav_reproduces === true);
  const notes = impl.events(piece);
  assert.deepEqual(
    notes,
    manifest.layers.flatMap((layer) => layer.events),
  );
  assert.ok(notes.length > 0);
  assert.equal(
    report.layers.reduce((n, layer) => n + layer.events, 0),
    notes.length,
  );

  const fails = (...files) => {
    const report = impl.check(...files);
    assert.ok(!report.pass);
    return report;
  };
  // One bit of the full mix flipped.
  const flipped = wav.slice();
  flipped[1000] ^= 1;
  let r = fails(record, manifestJson, stem, flipped);
  assert.ok(r.manifest_matches && r.stem.wav_reproduces === true && !r.mix_reproduces);
  // The same manifest written differently: the same events, but not the text the record names.
  r = fails(record, JSON.stringify(manifest), stem, wav);
  assert.ok(!r.manifest_matches && r.stem.wav_reproduces === true && r.mix_reproduces);
  // Another note in the manifest.
  const edited = structuredClone(manifest);
  edited.layers[0].events[0].hz *= 2;
  r = fails(record, impl.manifest_to_json(edited), stem, wav);
  assert.ok(!r.manifest_matches && r.stem.wav_reproduces === false && !r.mix_reproduces);
  // Another render setting in the record.
  const louder = structuredClone(record);
  louder.plan.layers[0].gain *= 1.01;
  r = fails(louder, manifestJson, stem, wav);
  assert.ok(r.manifest_matches && r.stem.wav_reproduces === true && !r.mix_reproduces);
  // Another piece's files.
  const other = impl.render(short(3));
  assert.ok(!fails(record, manifestJson, stem, other.wav).mix_reproduces);
  assert.equal(fails(record, manifestJson, other.stem_wav, wav).stem.wav_reproduces, false);
  // Other options in the record: composing them does not give this record and manifest.
  for (const change of [{ seed: 5 }, { species: "mouse" }, { heart_seconds: 60 }]) {
    r = fails({ ...record, options: { ...record.options, ...change } }, manifestJson, stem, wav);
    assert.ok(!r.composed && r.manifest_matches && r.mix_reproduces, JSON.stringify(change));
  }
  // Another frame count or level in the record's audio block: it no longer describes the full mix.
  for (const change of [{ frames: 1 }, { peak_dbfs: -30 }]) {
    r = fails({ ...record, audio: { ...record.audio, ...change } }, manifestJson, stem, wav);
    assert.ok(!r.mix_reproduces && r.composed && r.manifest_matches, JSON.stringify(change));
  }
  // The check also runs at 300 Hz, where the onset detector's default step is under one sample.
  const low = impl.render(impl.compose({ ...brief, sample_rate: 300 }));
  assert.ok(impl.check(low.record, low.manifest_json, low.stem_wav, low.wav).pass);
  // A Node Buffer is a Uint8Array: files read from disk can be checked as they are.
  assert.ok(impl.check(record, manifestJson, Buffer.from(stem), Buffer.from(wav)).pass);
  // So is a Uint8Array of another realm (an iframe's, a vm context's), which is no instance of this
  // realm's Uint8Array; a view over part of a larger buffer is read as that part.
  const foreign = vm.runInNewContext("new Uint8Array(n)", { n: stem.length });
  foreign.set(stem);
  assert.ok(!(foreign instanceof Uint8Array));
  const padded = new Uint8Array(wav.length + 16);
  padded.set(wav, 8);
  assert.ok(impl.check(record, manifestJson, foreign, padded.subarray(8, 8 + wav.length)).pass);
});

test("a piece that cannot fit in WebAssembly's memory is refused before anything is rendered", () => {
  assert.equal(impl.max_frames(), 32_000_000);
  // Composing is data: the released lengths at 192 kHz are allowed options, and 59 million frames.
  const piece = impl.compose({ sample_rate: 192000 });
  const { movements, master } = piece.plan;
  const frames = (movements[3].start_s + movements[3].duration_s + master.gap_s + master.reverb_t60_s) * 192000 - 1;
  assert.equal(frames, 59_135_999);
  const refused = /^Error: piece must be at most 32000000 frames long to be rendered in WebAssembly, which addresses at most 4 GiB of memory, got 59135999: lower sample_rate or shorten the movements$/;
  const start = performance.now();
  assert.throws(() => impl.render(piece), refused);
  assert.throws(() => impl.mix(piece), refused);
  // A record with such a plan is refused in the same way.
  const { record, manifest, manifest_json: manifestJson, stem_wav: stem, wav } = impl.render(short());
  const long = { ...record, plan: piece.plan };
  assert.throws(() => impl.rebuild(long, manifest), refused);
  assert.throws(() => impl.check(long, manifestJson, stem, wav), refused);
  // The limit covers the notes: one that would end after the piece is refused before it is played, in a
  // piece and in a manifest. Seventeen hours at 2 kHz are 120 million frames, more than the limit.
  const piece2k = short();
  const held = structuredClone(piece2k);
  held.series[0].mapping.duration_s = { kind: "constant", value: 60000 };
  const late = /^Error: events must be over, in frames, by the end of the gap after the last movement, got 1200\d{5}$/;
  assert.throws(() => impl.mix(held), late);
  assert.throws(() => impl.render(held), late);
  const stretched = structuredClone(manifest);
  stretched.layers[0].events[0].dur_s = 60000;
  assert.throws(() => impl.rebuild(record, stretched), late);
  assert.throws(() => impl.check(record, impl.manifest_to_json(stretched), stem, wav), late);
  assert.ok(performance.now() - start < 5000, "refusing must not render");
  // The limit is on frames, not on the sample rate: 192 kHz is fine for a short piece.
  const brief192 = impl.compose({ ...brief, sample_rate: 192000 });
  assert.equal(brief192.plan.sample_rate, 192000);
  assert.ok((brief192.plan.movements[3].start_s + 6 + 1.5 + 3) * 192000 < impl.max_frames());
});

test("results, defaults and whole numbers", () => {
  const piece = impl.compose();
  assert.deepEqual(piece, impl.compose({}));
  assert.deepEqual(piece, impl.compose(null));
  // A field set to undefined is a field left out.
  assert.deepEqual(piece, impl.compose({ seed: undefined, trace: undefined }));
  // The TypeScript declaration lets the argument be left out too.
  const declared = readFileSync(new URL("../pkg/node/fertilization_sonification_wasm.d.ts", import.meta.url), "utf8");
  assert.match(declared, /^export function compose\(options\?: any\): any;$/m);
  assert.deepEqual(piece.options, {
    species: "human",
    approach_seconds: 34,
    activation_seconds: 120,
    cleavage_seconds: 75,
    heart_seconds: 70,
    seed: 0,
    sample_rate: 44100,
  });
  assert.deepEqual(
    piece.plan.movements.map((m) => [m.name, m.start_s]),
    [
      ["I Approach", 0],
      ["II Activation", 35.5],
      ["III Cleavage", 157],
      ["IV Heart", 233.5],
    ],
  );
  assert.deepEqual([piece.info.title, piece.info.licence], ["Genesis", "CC-BY-4.0"]);
  const csv = impl.score_csv(piece.score);
  assert.ok(csv.startsWith("movement,biological event,real value / time,audio time (s),mapping\n"));
  assert.equal(csv.split("\n").length, piece.score.length + 2);
  assert.equal(
    impl.events(piece).length,
    piece.series.reduce((n, series) => n + series.times.length, 0),
  );
  assert.match(impl.version(), /^\d+\.\d+\.\d+$/);

  // Typed arrays inside the options are accepted.
  const t = Float64Array.from({ length: 151 }, (_, i) => 100 + 20 * i);
  const values = t.map((s) => 0.05 + 0.9 * Math.max(Math.sin(((s - 100) / 3000) * 3 * Math.PI), 0) ** 2);
  const measured = impl.compose({ ...brief, trace: { t, values }, seed: 3 });
  assert.equal(measured.info.title, "Genesis (measured calcium trace)");
  assert.deepEqual(measured.options.trace, { t: Array.from(t), values: Array.from(values) });
  assert.equal(impl.compose({ species: "mouse" }).info.title, "Genesis (mouse egg activation)");

  // A calcium trace from CSV text: the time unit scales the times and the values are normalised.
  const trace = impl.trace_from_csv("time_min,ratio\n0,1.0\n1,3.0\n2,2.0\n", 60);
  assert.deepEqual(trace.t, [0, 60, 120]);
  assert.ok(trace.values[0] === 0 && trace.values[1] > 0.999999 && trace.values[1] < 1);
  assert.deepEqual(impl.compose({ ...brief, trace }).plan.activation.trace, trace);

  // The seed and the sample rate are whole numbers in range: nothing is truncated or wrapped.
  assert.equal(impl.compose({ ...brief, seed: 2 ** 32 - 1 }).options.seed, 4294967295);
  assert.equal(impl.compose({ seed: 7.0, sample_rate: 192000 }).options.sample_rate, 192000);
  for (const [options, message] of [
    // The message names the option and the range it accepts.
    [{ seed: 1.5 }, /^Error: options: seed must be a whole number from 0 to 4294967295, got 1\.5$/],
    [{ seed: -1 }, /^Error: options: seed must be a whole number from 0 to 4294967295, got -1$/],
    [{ seed: 2 ** 32 }, /^Error: options: seed must be a whole number from 0 to 4294967295, got 4294967296$/],
    [{ seed: 2 ** 32 + 2 }, /^Error: options: seed must be a whole number from 0 to 4294967295, got 4294967298$/],
    [{ seed: NaN }, /^Error: options: NaN and the infinities are not JSON numbers$/],
    [{ seed: "7" }, /^Error: options: invalid type: string/],
    [{ seed: 7n }, /^Error: options: a value of type bigint cannot be read as JSON$/],
    [{ sample_rate: 44100.5 }, /^Error: options: sample_rate must be a whole number from 200 to 192000, got 44100\.5$/],
    [{ sample_rate: 2 ** 32 + 44100 }, /^Error: options: sample_rate must be a whole number from 200 to 192000, got 4295011396$/],
    [{ sample_rate: 192001 }, /^Error: sample_rate must be/],
    [{ sample_rate: 199 }, /^Error: sample_rate must be/],
  ]) {
    assert.throws(() => impl.compose(options), message, JSON.stringify(options, (_, v) => (typeof v === "bigint" ? `${v}n` : v)));
  }
});

test("errors name their argument", () => {
  const { record, manifest, manifest_json: manifestJson, stem_wav: stem, wav } = impl.render(short());
  for (const [call, message] of [
    [() => impl.compose({ approach_seconds: 5.9 }), /^Error: approach_seconds must be/],
    [() => impl.compose({ heart_seconds: 601 }), /^Error: heart_seconds must be/],
    // What JSON cannot hold is an error wherever it stands, also where a field may be left out:
    // JSON.stringify would write NaN and the infinities as null, and a Map, a Set, a Promise and most other
    // built-in objects as {}. An object must be a plain object, an array or a typed array.
    [() => impl.compose({ heart_seconds: NaN }), /^Error: options: NaN and the infinities are not JSON numbers$/],
    [() => impl.compose({ trace: NaN }), /^Error: options: NaN and the infinities are not JSON numbers$/],
    [() => impl.compose({ trace: -Infinity }), /^Error: options: NaN and the infinities are not JSON numbers$/],
    [() => impl.compose({ trace: { t: Float64Array.of(0, NaN), values: [0, 1] } }), /^Error: options: NaN and the infinities/],
    [() => impl.compose(new Map()), /^Error: options: a value of type Map cannot be read as JSON$/],
    [() => impl.compose({ trace: new Set([1]) }), /^Error: options: a value of type Set cannot be read as JSON$/],
    [() => impl.mix(new Map()), /^Error: piece: a value of type Map cannot be read as JSON$/],
    // A promise is an object without fields to JSON.stringify: options that were not awaited.
    [() => impl.compose(Promise.resolve({ seed: 1 })), /^Error: options: a value of type Promise cannot be read as JSON$/],
    [() => impl.compose({ trace: new WeakMap() }), /^Error: options: a value of type WeakMap cannot be read as JSON$/],
    [() => impl.compose(new ArrayBuffer(8)), /^Error: options: a value of type ArrayBuffer cannot be read as JSON$/],
    [() => impl.compose({ seed: new Number(3) }), /^Error: options: a value of type Number cannot be read as JSON$/],
    // A DataView is a view, but it has no elements to read as an array.
    [() => impl.compose({ trace: { t: new DataView(new ArrayBuffer(16)), values: [0, 1] } }), /^Error: options: a value of type DataView cannot be read as JSON$/],
    // The first such value is the one reported.
    [() => impl.compose({ seed: NaN, trace: new Map() }), /^Error: options: NaN and the infinities are not JSON numbers$/],
    // A Map of another realm is one too, though it is no instance of this realm's Map.
    [() => impl.compose(vm.runInNewContext("new Map([['seed', 3]])")), /^Error: options: a value of type Map cannot be read as JSON$/],
    [() => impl.compose({ trace: vm.runInNewContext("new Set([1])") }), /^Error: options: a value of type Set cannot be read as JSON$/],
    // JSON.stringify would leave out a field whose value is a function or a symbol: `seed: getSeed`
    // for `seed: getSeed()` is an error, not seed 0. Only undefined is a field left out.
    [() => impl.compose({ seed: () => 1 }), /^Error: options: a value of type function cannot be read as JSON$/],
    [() => impl.compose({ species: Symbol("mouse") }), /^Error: options: a value of type symbol cannot be read as JSON$/],
    [() => impl.compose({ trace: { t: [0, () => 1], values: [0, 1] } }), /^Error: options: a value of type function cannot be read as JSON$/],
    [() => impl.mix({ ...short(), score: Symbol("score") }), /^Error: piece: a value of type symbol cannot be read as JSON$/],
    [() => impl.compose({ trace: { t: [0, 5], values: [0.1, 1.5] } }), /^Error: trace must be/],
    // An object of the wrong shape is reported as such, not as invalid JSON.
    [() => impl.compose({ tempo: 120 }), /^Error: options: unknown field `tempo`, expected one of `species`/],
    [() => impl.compose({ species: "rabbit" }), /^Error: options: unknown variant `rabbit`/],
    [() => impl.compose({ heart_seconds: "70" }), /^Error: options: invalid type: string/],
    [() => impl.compose([]), /^Error: options: json must be a JSON object, got "an array"$/],
    [() => impl.compose("human"), /^Error: options: json must be a JSON object, got "text"$/],
    [() => impl.compose(() => 1), /^Error: options: a value of type function cannot be read as JSON$/],
    [() => impl.mix({}), /^Error: piece: missing field/],
    [() => impl.mix(), /^Error: piece must be a JSON value/],
    [() => impl.render([]), /^Error: piece: json must be a JSON object/],
    [() => impl.events(null), /^Error: piece: json must be a JSON object/],
    [() => impl.rebuild({ ...record, schema: "other" }, manifest), /^Error: record: schema must be genesis-piece\/0.1/],
    [() => impl.rebuild(record, { ...manifest, schema: "other" }), /^Error: manifest: schema must be/],
    [() => impl.rebuild(record, impl.render(impl.compose({ ...brief, sample_rate: 1000 })).manifest), /^Error: sample_rate must be the sample rate of the record's plan/],
    [() => impl.rebuild(record, Object.values(manifest)), /^Error: manifest: json must be a JSON object/],
    [() => impl.record_to_json({}), /^Error: record: missing field/],
    [() => impl.manifest_to_json({}), /^Error: manifest: .*missing field/],
    [() => impl.manifest_to_json([]), /^Error: manifest: json must be a JSON object/],
    [() => impl.score_csv([{ movement: "I" }]), /^Error: rows: missing field `event`/],
    [() => impl.score_csv({}), /^Error: rows: json must be a JSON array of score rows/],
    [() => impl.score_csv([["I", "event", "1 Hz", 1, "mapping", []]]), /^Error: rows: json must be a JSON object/],
    [() => impl.trace_from_csv("0,1\n1,2\n", 0), /^Error: time_unit_s must be/],
    // A number argument must be a number: text is not turned into one.
    [() => impl.trace_from_csv("0,1\n1,2\n"), /^Error: time_unit_s must be a number$/],
    [() => impl.trace_from_csv("0,1\n1,2\n", "60"), /^Error: time_unit_s must be a number$/],
    [() => impl.trace_from_csv("t,v\n", 1), /^Error: text must be/],
    [() => impl.check(record, "{", stem, wav), /^Error: invalid JSON/],
    [() => impl.check(record, "[]", stem, wav), /^Error: json must be a JSON object/],
    [() => impl.check(record, manifestJson, new Uint8Array(4), wav), /^Error: bytes must be a RIFF WAVE file/],
    // A WAV file must be a Uint8Array: not its name, nothing, an ArrayBuffer, an array of numbers
    // or another typed array.
    [() => impl.check(record, manifestJson, "stem.wav", wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, undefined, wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, null, wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, stem.buffer, wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, Array.from(stem), wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, new Float64Array(8), wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, stem), /^Error: wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, stem, wav.buffer), /^Error: wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, new Uint8ClampedArray(stem), wav), /^Error: stem_wav must be a Uint8Array$/],
    [() => impl.check(record, manifestJson, new DataView(stem.buffer), wav), /^Error: stem_wav must be a Uint8Array$/],
    // A record and a manifest at two sample rates: the same error whichever of the two is the higher.
    [() => impl.check({ ...record, plan: { ...record.plan, sample_rate: 1000 } }, manifestJson, stem, wav), /^Error: sample_rate must be the sample rate of the record's plan, got 2000$/],
    [() => impl.check({ ...record, plan: { ...record.plan, sample_rate: 4000 } }, manifestJson, stem, wav), /^Error: sample_rate must be the sample rate of the record's plan, got 2000$/],
    // A record whose own rate cannot be used is an error about that rate, not about the manifest's.
    [() => impl.check({ ...record, plan: { ...record.plan, sample_rate: 100 } }, manifestJson, stem, wav), /^Error: sample_rate must be from 200 to 192000 samples per second, got 100$/],
    [() => impl.rebuild({ ...record, plan: { ...record.plan, sample_rate: 0 } }, manifest), /^Error: sample_rate must be from 200 to 192000 samples per second, got 0$/],
    // A record whose plan has no movements cannot be checked: an error, as in Rust and Python.
    [() => impl.check({ ...record, plan: { ...record.plan, movements: [] } }, manifestJson, stem, wav), /^Error: movements must be at least one movement/],
    // Text arguments must be strings: the manifest's text, not the object, and CSV text.
    [() => impl.check(record, manifest, stem, wav), /^Error: manifest_json must be a string/],
    [() => impl.check(record, undefined, stem, wav), /^Error: manifest_json must be a string/],
    [() => impl.trace_from_csv(5, 60), /^Error: text must be a string/],
    [() => impl.trace_from_csv(new TextEncoder().encode("0,1\n1,2\n"), 60), /^Error: text must be a string/],
  ]) {
    assert.throws(call, message, String(call));
  }
});

test("objects are read as JSON.stringify reads them: toJSON first, then by their tag", async () => {
  // An object with a toJSON method is read as what the method returns: a Date is its ISO text and a
  // URL its address, which is text where text is meant (it reaches the manifest) and the wrong type
  // elsewhere.
  const piece = short();
  assert.equal(impl.render({ ...piece, info: { ...piece.info, title: new Date(0) } }).manifest.title, "1970-01-01T00:00:00.000Z");
  const row = { movement: new URL("file:///genesis"), event: "e", real: "r", audio_s: 1, mapping: "m", claims: [] };
  assert.ok(impl.score_csv([row]).endsWith("\nfile:///genesis,e,r,1.00,m\n"));
  assert.throws(() => impl.compose({ seed: new Date(0) }), /^Error: options: invalid type: string "1970-01-01T00:00:00.000Z"/);
  class Stored extends Map {
    toJSON() {
      return { seed: 9 };
    }
  }
  assert.equal(impl.compose(new Stored()).options.seed, 9);
  assert.equal(impl.compose({ seed: 1, toJSON: () => ({ seed: 4 }) }).options.seed, 4);
  // What toJSON returns is read by the same rules.
  assert.throws(() => impl.compose({ toJSON: () => new Map() }), /^Error: options: a value of type Map cannot be read as JSON$/);
  assert.throws(() => impl.compose({ trace: { toJSON: () => NaN } }), /^Error: options: NaN and the infinities are not JSON numbers$/);
  // An instance of a class is a plain object by its tag and is read by its own fields, unless the class
  // sets Symbol.toStringTag: then it is refused under that name, as a module namespace object is.
  class Plain {
    seed = 3;
  }
  class Tagged extends Plain {
    get [Symbol.toStringTag]() {
      return "Settings";
    }
  }
  assert.equal(impl.compose(new Plain()).options.seed, 3);
  assert.throws(() => impl.compose(new Tagged()), /^Error: options: a value of type Settings cannot be read as JSON$/);
  const namespace = await import("node:vm");
  assert.throws(() => impl.compose(namespace), /^Error: options: a value of type Module cannot be read as JSON$/);
});

test("a short piece composes, renders and checks within its time budget", () => {
  const start = performance.now();
  const piece = impl.compose({ ...brief, sample_rate: 8000 });
  const out = impl.render(piece);
  const report = impl.check(out.record, out.manifest_json, out.stem_wav, out.wav);
  const seconds = (performance.now() - start) / 1000;
  assert.ok(report.pass);
  const length = out.record.audio.frames / 8000;
  console.log(`# composed, rendered and checked ${length.toFixed(1)} s of 8 kHz audio in ${seconds.toFixed(2)} s`);
  assert.ok(seconds < 20, `took ${seconds} s`);
});
