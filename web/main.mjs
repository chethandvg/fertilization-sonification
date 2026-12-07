// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// The example page. It composes the piece as soon as it loads (the movements and the score are data,
// so they need no audio), renders the audio in a worker when asked, and plays it through Web Audio.

import { audioSummary, clock, duration, movementAt, movementRows, optionsFrom, scoreRows } from "./genesis.mjs";

const $ = (id) => document.getElementById(id);
const form = $("options");
const fields = $("fields");
const renderButton = $("render");
const playButton = $("play");
const busy = $("busy");
const status = $("status");
const position = $("position");
const movementBody = $("movement-rows");
const scoreBody = $("score-rows");

let worker = null; // started when first needed, ended after each render (failed or not), which gives its memory back
let nextId = 0;
const pending = new Map(); // the requests the worker has not answered yet
let piece = null; // the composed piece
let movements = []; // its movement rows
let rendering = false;
let context = null; // the AudioContext, made on the first press of Render
let buffer = null; // the full mix, decoded
let source = null; // the node that is playing
let startedAt = 0;
let ticker = 0;

const say = (text) => {
  status.textContent = text;
};

function endWorker(reason) {
  worker?.terminate();
  worker = null;
  for (const { reject } of pending.values()) reject(reason);
  pending.clear();
}

/** Sends a request to the worker; resolves with its answer. */
function ask(request) {
  if (!worker) {
    worker = new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
    worker.onmessage = ({ data }) => {
      const { resolve, reject } = pending.get(data.id);
      pending.delete(data.id);
      if (data.error === undefined) resolve(data);
      else reject(new Error(data.error));
    };
    worker.onerror = (event) => {
      event.preventDefault();
      endWorker(new Error("the WebAssembly package did not load. Build it (npm run build in bindings/wasm) and serve the repository root over http."));
    };
  }
  return new Promise((resolve, reject) => {
    pending.set(nextId, { resolve, reject });
    worker.postMessage({ ...request, id: nextId++ });
  });
}

/** Fills a table body with rows of text cells; with `headed`, the first cell of a row is its header. */
function fill(body, rows, headed) {
  const filled = rows.map((cells) => {
    const tr = document.createElement("tr");
    cells.forEach((text, i) => {
      const cell = document.createElement(headed && i === 0 ? "th" : "td");
      if (headed && i === 0) cell.scope = "row";
      cell.textContent = text;
      tr.append(cell);
    });
    return tr;
  });
  body.replaceChildren(...filled);
}

/** Marks the movement that is sounding, for the eye and for assistive technology. */
function mark(index) {
  [...movementBody.rows].forEach((row, i) => {
    if (i === index) row.setAttribute("aria-current", "true");
    else row.removeAttribute("aria-current");
  });
}

function stop() {
  if (!source) return;
  source.onended = null;
  source.stop();
  source = null;
  clearInterval(ticker);
  playButton.textContent = "Play";
  position.textContent = "";
  mark(-1);
}

function tick() {
  const t = context.currentTime - startedAt;
  const index = movementAt(movements, t);
  position.textContent = `${clock(t)} of ${duration(buffer.duration)}${index < 0 ? "" : `, ${movements[index].name}`}`;
  mark(index);
}

function play() {
  source = new AudioBufferSourceNode(context, { buffer });
  source.connect(context.destination);
  source.onended = stop;
  startedAt = context.currentTime;
  source.start();
  context.resume();
  playButton.textContent = "Stop";
  ticker = setInterval(tick, 250);
  tick();
}

/** Composes the piece for the form's options and shows its movements and its score. */
async function compose() {
  stop();
  buffer = null;
  playButton.disabled = true;
  renderButton.disabled = true;
  // An option that is not valid is named in the status line, with the browser's own reason. The focus
  // stays where it is: this runs on every change, also when the user has just left the field.
  const invalid = [...form.elements].find((control) => !control.validity.valid);
  if (invalid) {
    say(`The options are not valid. ${invalid.labels[0].textContent}: ${invalid.validationMessage} The tables show the last valid piece.`);
    return;
  }
  try {
    const options = optionsFrom(Object.fromEntries(new FormData(form)));
    const composed = await ask({ kind: "compose", options });
    piece = composed.piece;
    movements = movementRows(piece, composed.noteTimes);
    fill(
      movementBody,
      movements.map((m) => [m.name, `${m.start_s.toFixed(1)} s`, `${m.duration_s} s`, m.notes, m.layers]),
      true,
    );
    fill(scoreBody, scoreRows(piece), false);
    renderButton.disabled = false;
    say(`${piece.info.title}, composed: ${composed.noteTimes.length} notes, ${piece.plan.layers.length} continuous layers and ${piece.score.length} score rows. No audio is rendered yet.`);
  } catch (error) {
    say(`Error: ${error.message}`);
  }
}

/** Renders the composed piece in the worker and decodes the WAV file it returns. */
async function render() {
  if (rendering) return;
  if (buffer) {
    say("The audio is already rendered. Press Play.");
    return;
  }
  rendering = true;
  fields.disabled = true;
  busy.hidden = false;
  say("Rendering the audio. The full sample rate takes the longest.");
  const started = performance.now();
  try {
    // Inside the try: if the browser cannot make an AudioContext, the constructor throws here, and
    // the page must then say so and give its options back.
    context ??= new AudioContext();
    // The worker is ended as soon as it has answered, before the file is decoded, and after a render
    // that failed too: its memory is given back, and a module that stopped is not asked again.
    const { wav, record } = await ask({ kind: "render", piece }).finally(() => endWorker(new Error("the worker was ended")));
    buffer = await context.decodeAudioData(wav.buffer);
    playButton.disabled = false;
    say(`Audio ready, rendered in ${((performance.now() - started) / 1000).toFixed(1)} s: ${audioSummary(record)}.`);
  } catch (error) {
    say(`Error: ${error.message}`);
  } finally {
    rendering = false;
    fields.disabled = false;
    busy.hidden = true;
  }
}

form.addEventListener("change", compose);
form.addEventListener("submit", (event) => event.preventDefault());
renderButton.addEventListener("click", render);
playButton.addEventListener("click", () => (source ? stop() : play()));
compose();
