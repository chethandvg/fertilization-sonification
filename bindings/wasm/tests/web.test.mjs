// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// The example page (web/), as far as Node can test it: the functions of web/genesis.mjs and of the
// package that the page and its worker call, the worker's own module with the browser build of the
// package, the page's own files, and the local server. What only a browser can show (the document and
// the script that fills it, a real worker thread, the sound) is not tested here.

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { get } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, relative, sep } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { answer, audioSummary, clock, duration, failure, movementAt, movementRows, optionsFrom, scoreRows } from "../../../web/genesis.mjs";
import { serve } from "../../../web/serve.mjs";

// The nodejs target: the same WebAssembly module the page loads through the web target.
const api = createRequire(import.meta.url)("../pkg/node/fertilization_sonification_wasm.js");
const web = new URL("../../../web/", import.meta.url);
const read = (name) => readFileSync(new URL(name, web), "utf8");

test("the worker's answers: the piece as data first, the audio on request", () => {
  const form = { species: "mouse", seed: "7", sample_rate: "22050" }; // a form's values are text
  assert.deepEqual(optionsFrom(form), { species: "mouse", seed: 7, sample_rate: 22050 });
  const composed = answer(api, { kind: "compose", options: optionsFrom(form) });
  assert.deepEqual(Object.keys(composed), ["piece", "noteTimes"]);
  assert.deepEqual(composed.piece, api.compose({ species: "mouse", seed: 7, sample_rate: 22050 }));
  assert.equal(composed.noteTimes.length, api.events(composed.piece).length);
  assert.ok(composed.noteTimes.every(Number.isFinite));

  const options = { approach_seconds: 6, activation_seconds: 6, cleavage_seconds: 6, heart_seconds: 6, sample_rate: 2000 };
  const { piece } = answer(api, { kind: "compose", options });
  const rendered = answer(api, { kind: "render", piece });
  assert.deepEqual(Object.keys(rendered), ["wav", "record"]);
  assert.ok(rendered.wav instanceof Uint8Array && rendered.wav.length === 44 + 4 * rendered.record.audio.frames);
  assert.equal(new TextDecoder().decode(rendered.wav.subarray(0, 4)), "RIFF");
  assert.deepEqual(rendered, { wav: api.render(piece).wav, record: api.render(piece).record });
  // The worker posts its answers: both can be cloned, and the WAV file's buffer can be handed over.
  assert.deepEqual(structuredClone(composed), composed);
  const length = rendered.wav.length;
  const posted = structuredClone(rendered, { transfer: [rendered.wav.buffer] });
  assert.ok(posted.wav.length === length && rendered.wav.length === 0);

  assert.throws(() => answer(api, { kind: "play" }), /^Error: unknown request: play$/);
  assert.throws(() => answer(api, { kind: "compose", options: optionsFrom({ ...form, seed: "1.5" }) }), /seed must be/);
  assert.throws(() => answer(api, { kind: "compose", options: optionsFrom({ ...form, seed: "x" }) }), /^Error: options: /);
  assert.throws(() => answer(api, { kind: "render", piece: null }), /^Error: piece: /);
  // A piece too long for WebAssembly's memory is refused with a message, before anything is rendered.
  const long = answer(api, { kind: "compose", options: { sample_rate: 192000 } }).piece;
  assert.throws(() => answer(api, { kind: "render", piece: long }), /^Error: piece must be at most 32000000 frames long/);
  // What the worker reports: an error's message, and a trap's bare message put into words.
  assert.equal(failure(new Error("seed must be whole")), "seed must be whole");
  assert.equal(failure("text"), "text");
  assert.equal(
    failure(new WebAssembly.RuntimeError("unreachable")),
    "the WebAssembly module stopped (unreachable). It may have run out of memory: try a lower sample rate.",
  );
});

test("the worker's module: it loads the browser build and answers what it is sent", async () => {
  // Node has no worker scope and does not fetch files, so both are stood in for; everything else is the
  // worker's own code and the package's web target, the files the page loads.
  const replies = [];
  const [scope, fetching] = [globalThis.self, globalThis.fetch];
  globalThis.self = { postMessage: (message, transfer = []) => replies.shift()({ message, transfer }) };
  globalThis.fetch = async (address) => new Response(readFileSync(fileURLToPath(address)), { headers: { "Content-Type": "application/wasm" } });
  try {
    await import("../../../web/worker.mjs");
    const ask = (request) =>
      new Promise((resolve) => {
        replies.push(resolve);
        globalThis.self.onmessage({ data: request });
      });
    const options = { approach_seconds: 6, activation_seconds: 6, cleavage_seconds: 6, heart_seconds: 6, sample_rate: 2000 };
    const composed = await ask({ id: 1, kind: "compose", options });
    assert.deepEqual(Object.keys(composed.message), ["id", "piece", "noteTimes"]);
    assert.deepEqual([composed.message.id, composed.transfer], [1, []]);
    // The browser build gives what the Node build gives.
    assert.deepEqual(composed.message.piece, api.compose(options));
    const rendered = await ask({ id: 2, kind: "render", piece: composed.message.piece });
    assert.deepEqual(Object.keys(rendered.message), ["id", "wav", "record"]);
    assert.deepEqual(rendered.message.record, api.render(composed.message.piece).record);
    // The WAV file is handed over, not copied.
    assert.deepEqual(rendered.transfer, [rendered.message.wav.buffer]);
    // An error comes back as its message, under the request's id.
    assert.deepEqual((await ask({ id: 3, kind: "compose", options: { seed: 1.5 } })).message, {
      id: 3,
      error: "options: seed must be a whole number from 0 to 4294967295, got 1.5",
    });
    assert.deepEqual((await ask({ id: 4, kind: "play" })).message, { id: 4, error: "unknown request: play" });
    // So does the refusal of a piece that WebAssembly's memory cannot hold: an error, not a trap.
    const long = (await ask({ id: 5, kind: "compose", options: { sample_rate: 192000 } })).message.piece;
    const refused = (await ask({ id: 6, kind: "render", piece: long })).message;
    assert.deepEqual(Object.keys(refused), ["id", "error"]);
    assert.match(refused.error, /^piece must be at most 32000000 frames long to be rendered in WebAssembly/);
  } finally {
    [globalThis.self, globalThis.fetch] = [scope, fetching];
  }
});

test("what the tables show", () => {
  const { piece, noteTimes } = answer(api, { kind: "compose", options: optionsFrom({ species: "human", seed: "0", sample_rate: "44100" }) });
  const rows = movementRows(piece, noteTimes);
  assert.deepEqual(
    rows.map((row) => [row.name, row.start_s, row.duration_s]),
    [
      ["I Approach", 0, 34],
      ["II Activation", 35.5, 120],
      ["III Cleavage", 157, 75],
      ["IV Heart", 233.5, 70],
    ],
  );
  // Every note and every continuous layer belongs to one movement.
  assert.equal(
    rows.reduce((n, row) => n + row.notes, 0),
    noteTimes.length,
  );
  assert.equal(
    rows.reduce((n, row) => n + row.layers, 0),
    piece.plan.layers.length,
  );
  assert.equal(rows[0].notes, 0); // movement I has no events: its voices are continuous layers
  assert.ok(rows.every((row) => row.layers > 0));

  // The score table has the score CSV's five columns, with the same text, and the claim ids: a score row
  // built from a table row's five cells alone is written as that row's line of the CSV.
  const cells = scoreRows(piece);
  const lines = api.score_csv(piece.score).split("\n");
  assert.equal(cells.length, piece.score.length);
  cells.forEach((row, i) => {
    assert.equal(row.length, 6);
    const [movement, event, real, time, mapping] = row;
    assert.equal(time, Number(time).toFixed(2));
    const again = api.score_csv([{ movement, event, real, audio_s: Number(time), mapping, claims: [] }]);
    assert.equal(again, `${lines[0]}\n${lines[i + 1]}\n`);
    assert.equal(row[5], piece.score[i].claims.join(", "));
  });
  assert.ok(cells.some((row) => row[5].includes("bio:")));
  for (const mark of [" (drawn)", " (model)", " (assumed)", " (interpolated)"]) assert.ok(cells.some((row) => row[2].endsWith(mark)), mark);

  const { movements } = piece.plan;
  assert.deepEqual(
    [0, 33.99, 34, 35.49, 35.5, 155.49, 155.5, 233.5, 303.49, 303.5, 400].map((t) => movementAt(movements, t)),
    [0, 0, -1, -1, 1, 1, -1, 3, 3, -1, -1],
  );
  assert.deepEqual(
    [0, 0.99, 59.9, 60, 157, 307.99, -1].map(clock),
    ["0:00", "0:00", "0:59", "1:00", "2:37", "5:07", "0:00"],
  );
});

test("the rendered file in words", () => {
  const record = { plan: { sample_rate: 2000 }, audio: { frames: 250000, peak_dbfs: -1.004, rms_dbfs: -19.96, sha256: "ab12" } };
  assert.equal(audioSummary(record), "2:05 of 16-bit stereo at 2000 Hz, peak -1.0 dBFS, RMS -20.0 dBFS, SHA-256 ab12");
  // The released piece is one frame short of 308 s: a length is given to the nearest second.
  const { piece } = answer(api, { kind: "compose", options: {} });
  const { plan } = piece;
  const end = plan.movements[3].start_s + plan.movements[3].duration_s + plan.master.gap_s + plan.master.reverb_t60_s;
  assert.equal(end, 308);
  assert.deepEqual([duration(end - 1 / plan.sample_rate), clock(end - 1 / plan.sample_rate)], ["5:08", "5:07"]);
});

test("the page's files: every id the script uses, every file it loads, and nothing from elsewhere", () => {
  const [html, main, worker] = ["index.html", "main.mjs", "worker.mjs"].map(read);
  const ids = [...main.matchAll(/\$\("([^"]+)"\)/g)].map((m) => m[1]);
  assert.ok(ids.length >= 9);
  for (const id of ids) assert.ok(html.includes(` id="${id}"`), `index.html has no element with id ${id}`);
  // Every form control has a label, and the form's names are the ones optionsFrom reads.
  const controls = [...html.matchAll(/<(?:input|select)\b[^>]*\bid="([^"]+)"[^>]*\bname="([^"]+)"/g)];
  assert.deepEqual(
    controls.map((m) => m[2]),
    ["species", "seed", "sample_rate"],
  );
  for (const [, id] of controls) assert.ok(html.includes(`<label for="${id}">`), `no label for ${id}`);
  // The files the page, its script and its worker load are there (the package after `npm run build`).
  const loads = [
    ...[...html.matchAll(/(?:src|href)="([^"]+)"/g)].map((m) => m[1]),
    ...[...`${main}\n${worker}`.matchAll(/(?:from|new URL\()\s*"(\.[^"]+)"/g)].map((m) => m[1]),
  ];
  assert.ok(loads.length >= 7, String(loads));
  for (const path of loads) assert.ok(existsSync(new URL(path, web)), `${path} is missing`);
  // No address outside the page's own origin (an absolute or protocol-relative URL, a CSS import or
  // url()), and no autoplay attribute.
  for (const [name, text] of Object.entries({ html, main, worker, genesis: read("genesis.mjs") })) {
    assert.ok(!/https?:|["'(]\/\/|@import|\burl\(/.test(text), `${name} names an outside address`);
    assert.ok(!/autoplay/i.test(text), `${name} has an autoplay attribute`);
  }
  assert.ok(/<html lang="en-GB">/.test(html) && /prefers-color-scheme|color-scheme: light dark/.test(html));
  assert.ok(html.includes("Nothing here is a recording") && html.includes("CC BY 4.0"));
});

test("the local server serves the page's files, and only those, with the types a browser needs", async () => {
  const server = await serve(0);
  const origin = `http://127.0.0.1:${server.address().port}`;
  const outside = mkdtempSync(join(tmpdir(), "genesis-"));
  try {
    for (const [path, type] of [
      ["/web/", "text/html; charset=utf-8"],
      ["/web/index.html", "text/html; charset=utf-8"],
      ["/web/main.mjs", "text/javascript; charset=utf-8"],
      ["/web/worker.mjs", "text/javascript; charset=utf-8"],
      ["/bindings/wasm/pkg/web/fertilization_sonification_wasm.js", "text/javascript; charset=utf-8"],
      ["/bindings/wasm/pkg/web/fertilization_sonification_wasm_bg.wasm", "application/wasm"],
      ["/LICENSE", "text/plain; charset=utf-8"],
      ["/LICENSES/CC-BY-4.0.txt", "text/plain; charset=utf-8"],
      ["/LICENSES/CC-BY-NC-4.0.txt", "text/plain; charset=utf-8"],
    ]) {
      const response = await fetch(origin + path);
      assert.equal(response.status, 200, path);
      assert.equal(response.headers.get("content-type"), type, path);
      assert.ok((await response.arrayBuffer()).byteLength > 0, path);
    }
    assert.equal(await (await fetch(`${origin}/web/`)).text(), read("index.html"));
    // A folder without its last slash is sent to the address with it, where relative addresses work.
    const moved = await fetch(`${origin}/web`, { redirect: "manual" });
    assert.deepEqual([moved.status, moved.headers.get("location")], [301, "/web/"]);
    // Nothing outside the repository (a file that exists there, reached through encoded slashes),
    // nothing missing, nothing written.
    writeFileSync(join(outside, "secret.txt"), "outside the repository\n");
    const escape = relative(fileURLToPath(new URL("..", web)), join(outside, "secret.txt"));
    const paths = [`/${escape.split(sep).map(encodeURIComponent).join("%2f")}`, "/web/nothing.mjs", "/..%5c..%5cCargo.toml", "/web/%00", "/%E0%A4%A"];
    for (const path of paths) assert.equal((await fetch(origin + path)).status, 404, path);
    // An address that cannot be read as one, or that starts with two slashes (another host's, to a
    // browser that met it in a redirect), is not found either, and the server goes on serving.
    for (const path of ["//", "//[", "//?/x", "//web", "//web/"]) {
      const response = await fetch(origin + path, { redirect: "manual" });
      assert.deepEqual([response.status, response.headers.get("location")], [404, null], path);
    }
    assert.equal((await fetch(`${origin}/web//main.mjs`)).status, 200);
    assert.equal((await fetch(`${origin}/web/index.html`, { method: "POST", body: "x" })).status, 405);
    const head = await fetch(`${origin}/web/main.mjs`, { method: "HEAD" });
    assert.ok(head.status === 200 && (await head.text()) === "");
    // Only what the page loads is served. The rest of the repository's folder is not, however the
    // address is written: git's own files, a file whose name starts with a dot, the sources, the
    // manifests, the Node build of the package, a folder without an index.
    const unserved = [".gitignore", ".github/workflows/ci.yml", "Cargo.toml", "README.md", "src/lib.rs", "bindings/wasm/package.json", "bindings/wasm/pkg/node/fertilization_sonification_wasm.js"];
    for (const name of unserved) assert.ok(existsSync(new URL(`../${name}`, web)), `${name} is missing`);
    for (const path of [...unserved.map((name) => `/${name}`), "/", "/.git/HEAD", "/%2egitignore", "/web/..%2fCargo.toml", "/web%2f..%2f.git%2fHEAD", "/bindings/wasm/pkg/", "/LICENSES"]) {
      for (const method of ["GET", "HEAD"]) assert.equal((await fetch(origin + path, { method })).status, 404, `${method} ${path}`);
    }
    // A served file is found under its own name only. A file system that ignores letter case, as on
    // Windows, would also open it under that name in other letter case, and Windows with a stream name
    // or a slash after it, or with an encoded backslash for a slash: none of these is found, on any system.
    for (const path of ["/web/MAIN.MJS", "/web/INDEX.HTML", "/WEB/main.mjs", "/license", "/LICENSE/", "/LICENSES/cc-by-4.0.txt", "/web/main.mjs.", "/web/main.mjs::$DATA", "/web%5Cmain.mjs", "/LICENSES%5cCC-BY-4.0.txt"]) {
      assert.equal((await fetch(origin + path)).status, 404, path);
    }
    // Only a request whose Host header is localhost or 127.0.0.1 with the server's port, in any letter
    // case, is answered: a page of another site whose name was pointed at this computer asks under that
    // site's name. No other text that could be read as one of the two passes.
    const { port } = server.address();
    const asked = (host, second, path = "/web/main.mjs") =>
      new Promise((resolve, reject) => {
        const answered = (response) => resolve(response.resume().statusCode);
        // The headers as a list of names and values, which can hold the same header twice.
        const headers = second === undefined ? ["Host", host] : ["Host", host, "Host", second];
        get({ host: "127.0.0.1", port, path, headers }, answered).on("error", reject);
      });
    // A backslash sent as it is, where a slash belongs, finds no file either. fetch writes the slash
    // itself before it sends, so these go out through node:http, which sends the path as given.
    for (const path of ["/web\\main.mjs", "/LICENSES\\CC-BY-4.0.txt", "/web\\", "/web/\\main.mjs"]) {
      assert.equal(await asked(`localhost:${port}`, undefined, path), 404, path);
    }
    // In a query a backslash is no separator, so the file is still found under its own name.
    assert.equal(await asked(`localhost:${port}`, undefined, "/web/main.mjs?a\\b"), 200);
    assert.deepEqual(await Promise.all([`localhost:${port}`, `127.0.0.1:${port}`, `LOCALHOST:${port}`].map((host) => asked(host))), [200, 200, 200]);
    const others = ["", "evil.example", `evil.example:${port}`, `localhost.evil.example:${port}`, "localhost", `localhost:${port + 1}`, `[::1]:${port}`];
    const readAsLocal = [`evil.example@localhost:${port}`, `localhost:${port}/x`, `localhost:${port}?x`, `127.1:${port}`, `localhost:0${port}`, `localhost.:${port}`];
    for (const host of [...others, ...readAsLocal]) assert.equal(await asked(host), 403, host);
    // Nor does a request with two Host headers, whichever comes first.
    for (const hosts of [[`localhost:${port}`, "evil.example"], ["evil.example", `localhost:${port}`], [`localhost:${port}`, `localhost:${port}`]]) {
      assert.equal(await asked(...hosts), 403, String(hosts));
    }
  } finally {
    server.close();
    rmSync(outside, { recursive: true });
  }
});
