// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// The example page's logic without the page: what the worker answers and what the tables show.
// Nothing here touches the document or loads the WebAssembly package, so Node can test it
// (bindings/wasm/tests/web.test.mjs).

/** The options for `compose` from the form's values, which are text. */
export function optionsFrom({ species, seed, sample_rate }) {
  return { species, seed: Number(seed), sample_rate: Number(sample_rate) };
}

/**
 * What the worker answers to a request, with `api` the WebAssembly package.
 * `{kind: "compose", options}` gives the piece as data and the audio time of each of its notes;
 * `{kind: "render", piece}` gives the full mix as a WAV file (a `Uint8Array`) and the piece's record.
 */
export function answer(api, request) {
  switch (request.kind) {
    case "compose": {
      const piece = api.compose(request.options);
      return { piece, noteTimes: api.events(piece).map((event) => event.audio_s) };
    }
    case "render": {
      const { wav, record } = api.render(request.piece);
      return { wav, record };
    }
    default:
      throw new Error(`unknown request: ${request.kind}`);
  }
}

/**
 * What the worker reports when a request fails: the error's message. A WebAssembly trap has a bare message
 * such as "unreachable"; it is put into words, with the commonest cause, memory that could not grow.
 */
export function failure(error) {
  if (error instanceof WebAssembly.RuntimeError) {
    return `the WebAssembly module stopped (${error.message}). It may have run out of memory: try a lower sample rate.`;
  }
  return error instanceof Error ? error.message : String(error);
}

/** The index of the movement that sounds at audio time `t`, or -1 in the silence after a movement and in the tail. */
export function movementAt(movements, t) {
  return movements.findIndex((m) => t >= m.start_s && t < m.start_s + m.duration_s);
}

/** One row per movement: its name, start and length in seconds, and how many notes and continuous layers it has. */
export function movementRows(piece, noteTimes) {
  const { movements, layers } = piece.plan;
  const notes = movements.map(() => 0);
  for (const t of noteTimes) notes[movementAt(movements, t)] += 1;
  return movements.map((m, index) => ({
    name: m.name,
    start_s: m.start_s,
    duration_s: m.duration_s,
    notes: notes[index],
    layers: layers.filter((layer) => layer.movement === index).length,
  }));
}

/** The score table's cells, row by row: the five columns of the score CSV, then the claim ids. */
export function scoreRows(piece) {
  return piece.score.map((row) => [row.movement, row.event, row.real, row.audio_s.toFixed(2), row.mapping, row.claims.join(", ")]);
}

/** A time in seconds as minutes and whole seconds that have passed, such as 2:37. */
export function clock(seconds) {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** A length in seconds as minutes and seconds, to the nearest second: at the page's sample rates the piece ends one frame before or after a whole second. */
export function duration(seconds) {
  return clock(Math.round(seconds));
}

/** The rendered file in words, from the piece's record. */
export function audioSummary(record) {
  const { frames, peak_dbfs, rms_dbfs, sha256 } = record.audio;
  const rate = record.plan.sample_rate;
  return `${duration(frames / rate)} of 16-bit stereo at ${rate} Hz, peak ${peak_dbfs.toFixed(1)} dBFS, RMS ${rms_dbfs.toFixed(1)} dBFS, SHA-256 ${sha256}`;
}
