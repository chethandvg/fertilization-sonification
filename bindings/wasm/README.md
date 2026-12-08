# Genesis: fertilization sonification: WebAssembly bindings

WebAssembly build of [fertilization-sonification](https://github.com/chethandvg/fertilization-sonification) for browsers and Node. The functions have the Rust names. WebAssembly has its own maths library, so results that use exp, log, pow, sin or cos (rendered samples among them) can differ from the native build in their last bits; CI checks `compose`, `mix`, `render` and `score_csv` against the shared golden vectors within their tolerance (1e-9), and the SHA-256s of four short rendered pieces exactly; this package's own tests check the other functions.

```bash
npm install @chethandvg/fertilization-sonification
```

In Node the package is ready as soon as it is loaded, with `require` or with `import`:

```js
const genesis = require("@chethandvg/fertilization-sonification");

// Composing is pure data. Without options it is the released piece.
const piece = genesis.compose();
console.log(piece.plan.movements.map((m) => m.start_s)); // [ 0, 35.5, 157, 233.5 ]
console.log(genesis.events(piece).length, piece.plan.layers.length, piece.score.length); // 256 54 67

// Rendering is audio. A short, low-rate version is quick.
const brief = { approach_seconds: 6, activation_seconds: 6, cleavage_seconds: 6, heart_seconds: 6, sample_rate: 2000 };
const out = genesis.render(genesis.compose(brief)); // { manifest, manifest_json, stem_wav, wav, record }
console.log(out.record.audio.frames, out.wav.length); // 65999 264040

// The four artefacts belong together, byte for byte, and are what the record's options compose.
const report = genesis.check(out.record, out.manifest_json, out.stem_wav, out.wav);
console.log(report.pass); // true
```

The `/web` build is for browsers. It is an ES module that fetches its `.wasm` file from beside itself, so wait for its default export once before calling anything. The bare name below needs a bundler or an import map; a page can also import the file by its path, `pkg/web/fertilization_sonification_wasm.js`, as `web/worker.mjs` does. A bundler that builds for browsers gets this build for the package's bare name too.

```js
import init, * as genesis from "@chethandvg/fertilization-sonification/web";

await init();
console.log(genesis.version()); // "0.1.1"
```

If your bundler does not copy the `.wasm` file for you, import it by its path, `@chethandvg/fertilization-sonification/pkg/web/fertilization_sonification_wasm_bg.wasm`, and hand its address to the default export: `await init({ module_or_path: url })`.

Both builds come with TypeScript declarations. `package.json` asks for Node 24 or later (`engines`), the version the tests run under.

**Values.** Options, pieces, manifests, records and reports are plain objects in the JSON shape of the Rust types (typed arrays inside them are accepted). The full mix comes back as a `Float64Array`, WAV files as `Uint8Array`s.

**Functions.**

- `compose(options)` takes an object with any of `species` (`"human"` or `"mouse"`), `trace` (`{ t, values }`), `approach_seconds`, `activation_seconds`, `cleavage_seconds`, `heart_seconds`, `seed` and `sample_rate`. The missing ones keep their defaults, and `undefined` is the released piece (the TypeScript declaration lets the argument be left out).
- `seed` (0 to 2³² − 1) and `sample_rate` (200 to 192,000) are ordinary numbers that must be whole and in range: 1.5, −1 and 2³² are errors, and nothing is truncated or wrapped. No function takes a whole number as an argument of its own.
- `render(piece)` returns a plain object with the fields of the Rust `Rendered`: `manifest`, `manifest_json` (the manifest's text, for the file), `stem_wav`, `wav` and `record`. `mix(piece)` returns the full mix as samples.
- `check(record, manifest_json, stem_wav, wav)` takes the manifest as the text `render` gave, because the record holds the SHA-256 of that text. Its report's `composed` says whether the record and the manifest are what `compose` gives for the record's options, and `pass` needs that too. `rebuild(record, manifest)` gives the full mix's WAV file again.
- `mix`, `render`, `rebuild` and `check` refuse a piece of more than `max_frames()` frames, 32 million, with an error (see Cost below). As in every build, they also refuse a note that would end after the piece, before any note is played.
- Four methods of the Rust types are functions here: `events(piece)`, `trace_from_csv(text, time_unit_s)`, `manifest_to_json(manifest)` and `record_to_json(record)`. `version()` gives the crate's version, and `max_frames()` the longest piece this build renders.
- The constants of the Rust crate are not exported. Their values: movements are 6 to 600 s long and the sample rate is 200 to 192,000 Hz; the record's schema is `genesis-piece/0.1`; `check` tells two onsets apart from 30 ms; the score's header is the line that `score_csv([])` returns; the creator and the licence are in the `info` of every composed piece.

**Errors.** Invalid input throws an `Error` with the Rust error's message, which names the option or field. When an object cannot be read as the Rust type, the message starts with the argument's name: ``options: unknown field `tempo`, expected one of …`` or `options: seed must be a whole number from 0 to 4294967295, got 1.5`. An array where an object is meant is an error, and so is a score row given as an array. Text arguments must be strings and `time_unit_s` a number: `"60"` is an error, not 60. The two WAV files of `check` must be `Uint8Array`s (a Node `Buffer` is one): `stem_wav must be a Uint8Array` for a file's name, `undefined`, an `ArrayBuffer` or an array of numbers. Objects are read through `JSON.stringify`, which alone would write `NaN` and the infinities as `null`, leave out a field whose value is a function or a symbol (`seed: getSeed` written for `seed: getSeed()`), and write a `Map`, a `Set`, a `Promise` (options that were not awaited) and most other built-in objects as `{}`. All of these are errors wherever they stand in an object, also in a field that may be left out: a number must be finite, and an object must be a plain object, an array or a typed array. Two things follow from reading as `JSON.stringify` does. An object with a `toJSON` method is read as what that method returns, and these rules apply to that: a `Date` is its ISO text and a `URL` its address, which pass where text is meant (a title) and are an error of the wrong type elsewhere (`seed: new Date()`). And an object is known by its tag (`Object.prototype.toString`): an instance of a class of your own is read as a plain object, by its own fields, unless the class sets `Symbol.toStringTag`, in which case it is refused under that name, as a module namespace object is (`Module`). The messages are `options: NaN and the infinities are not JSON numbers` and, as in Python, `options: a value of type Promise cannot be read as JSON` (or `function`, `symbol`, `bigint`, `Map`, `DataView` and so on). Only `undefined` is a field left out. Objects made in another realm (an iframe, a Node `vm` context) are known for what they are, a `Uint8Array` among them. As in Rust, `check` throws for files it cannot check at all, a record and a manifest at two sample rates among them.

**Licence.** Code: PolyForm Noncommercial License 1.0.0 ([LICENSE](https://github.com/chethandvg/fertilization-sonification/blob/main/LICENSE), in the package). Music, audio, scores and manifests: CC BY 4.0 ([text](https://github.com/chethandvg/fertilization-sonification/blob/main/LICENSES/CC-BY-4.0.txt)). The package also has the records of [biological-rhythms-dataset](https://github.com/chethandvg/biological-rhythms-dataset) built in; they are data under CC BY-NC 4.0 ([text](https://github.com/chethandvg/biological-rhythms-dataset/blob/main/LICENSES/CC-BY-NC-4.0.txt), in the package as `LICENSE-CC-BY-NC-4.0.txt`).

## Building from source

These steps are for a clone of the repository, in `bindings/wasm`; the installed package holds only the two builds.

```bash
npm install
npm run build   # pkg/web for browsers, pkg/node for Node
npm test
```

Building needs Rust with the `wasm32-unknown-unknown` target and the `wasm-bindgen` CLI at the version pinned in `Cargo.toml`. `npm test` is run under Node 24, the version CI uses; the tests have not been tried under an earlier one.

## The example page

[`web/`](https://github.com/chethandvg/fertilization-sonification/tree/main/web) is in the repository, not in the npm package. It holds a plain page that plays the piece in a browser:

| File | What it is |
|---|---|
| `index.html` | the page: the options, a button that renders and one that plays and stops, the movements and the score |
| `main.mjs` | the page's script: it asks the worker, fills the tables and plays the audio through Web Audio |
| `worker.mjs` | a worker that loads `pkg/web` and composes and renders, so that the page does not freeze |
| `genesis.mjs` | what the two share, without the document: the worker's answers and the rows of the tables |
| `serve.mjs` | a small static server for this page, on this computer only, without dependencies |

The page composes the piece as soon as it loads and shows its four movements and its score before any audio exists; the audio is rendered only when you ask for it, and nothing plays by itself. It loads nothing from outside its own files, follows the system's light or dark setting, and works from the keyboard. It says that nothing in the piece is a recording and gives the licence of the audio (CC BY 4.0). It is a functional example and is not deployed anywhere: the styled player will be built from the shared design system (Sprint 4 of the project).

Modules, workers and WebAssembly need http, so serve the page after `npm run build`:

```bash
node web/serve.mjs          # from the repository's root; then open http://localhost:8000/web/
node web/serve.mjs 8080     # another port
```

`serve.mjs` listens on 127.0.0.1 only and answers only a request whose Host header is `localhost` or `127.0.0.1` with its port, in any letter case. Every other request that has a Host header gets 403: another host name, an empty header, two Host headers, and text that only reads like one of the two names (a user name before the host, a path after the port, `127.1`). An HTTP/1.1 request with no Host header at all gets 400 from Node itself, before the server's rule. It serves what the page loads (`web/`, `bindings/wasm/pkg/web/`, `LICENSE` and `LICENSES/`) and nothing else: no other file of the repository's folder (git's own files, the sources, the tool's `output/`), and nothing outside it. A file is found under its own name only: not as `MAIN.MJS`, which Windows would open too, not with a backslash for a slash (sent as it is, or encoded as `%5C`), and not behind a symbolic link or a junction. Any other static server will do if it serves the repository from its root, `.mjs` files as JavaScript and `.wasm` files as `application/wasm`; not every one does, and one that serves the whole folder also serves `.git` and whatever else lies in it.

## Cost

Rendering the released piece (308 s at 44.1 kHz) took 19.4 to 20.3 s in WebAssembly under Node 24 (five runs) and 21.2 s in the page in Chromium 156, decoding included, where the native build takes about 12 s. The WebAssembly memory grew to 1,060 MiB (measured on an AMD Ryzen 7 6800H under Windows). `render` plays the notes twice, once for the events stem and once for the full mix, and it cannot report progress or be cancelled; the page shows a progress bar without a percentage and can only end its worker.

The page therefore also offers two previews, 22,050 Hz (9.6 s and 531 MiB under Node) and 11,025 Hz (4.6 s and 268 MiB), and it ends its worker after each render, failed or not, so that the browser can release that memory. A phone or another device with little memory should use a preview; if the module stops for lack of memory, the page says so and suggests a lower sample rate.

**The limit.** A WebAssembly module addresses at most 4 GiB, and a render that does not fit stops the module with a trap (`RuntimeError: unreachable`) that leaves its memory allocated. So `mix`, `render`, `rebuild` and `check` refuse a piece of more than 32 million frames (`max_frames()`; 12 minutes at 44.1 kHz, 2.4 times the released piece) with an error that names the limit, before any audio is made. The limit is on the piece's length, which its plan gives; it holds for the notes too, because the core refuses a note that would end after the piece before it plays any (a note of 60,000 s in a 33 s piece is an error at once, in a piece and in a manifest given to `rebuild` or `check`). The options allow longer pieces (four movements of 600 s, or the released lengths at 192 kHz, which are 59 million frames): render those with the native build or the Python bindings. The limit comes from these measurements under Node 24: `render` needed up to 83 bytes of memory a frame (1,060 MiB for the released piece's 13.6 million frames, 2,476 MiB for 32.0 million frames at 44.1 kHz), and `check`, started in a fresh module, up to 99 bytes a frame (2,995 MiB for 31.9 million frames at 192 kHz, the largest of four runs at the limit, about three quarters of the 4,096 MiB there are). At 40 million frames `check` grew the memory to 3,760 MiB, which leaves too little room. A piece of 32,016,599 frames was refused at once, with the memory still at 2 MiB.

In these runs the WebAssembly build wrote the same bytes as the native build of the same machine: the full mix and the events stem had equal SHA-256s under Node, and the full mix in the browser. That is a measurement, not a guarantee for other machines or toolchains.

## What is tested

`npm test` checks, besides the golden vectors:

- the functions of `genesis.mjs` and of the package that the page and its worker call, among them the refusal of a piece that is too long and the words for a module that stopped;
- the worker's own module, run in Node with the `pkg/web` build that the page loads (Node stands in for the worker's scope and for fetching the file);
- the page's own files: every element the script uses, a label for every control, every file it loads, no address outside the page's origin, no autoplay attribute;
- the local server: the types it gives the page's files, that it serves no other file of the repository, nothing outside it and no file under another spelling of its name, and that it refuses every Host header but its own two.

CI runs it on Linux. The document, a real worker thread and Web Audio need a browser and are not part of CI: `main.mjs` has no automated test.

For this release the page was run in Chromium 156, outside the automated tests. It composed, rendered the released piece with the SHA-256 that Node and the native build give, showed its error message when the package is missing, followed the light and the dark setting, and started and stopped playing, from the keyboard too. A preview decoded by the browser at its own sample rate held the file's samples (largest difference 2.7e-5, less than one 16-bit step). Those runs checked what the page shows and that its clock runs while it plays.

After later changes to the page (its worker ends after a failed render too, a module that stops is reported in words, and the movements table has a scrolling region of its own) it was run once more in Chromium 156. It composed, rendered the 11,025 Hz preview in 4.9 s with the SHA-256 that Node gives for that rate, played with its clock running and the sounding movement marked, stopped when Space was pressed on the button, and composed again in a new worker when the seed was changed. At a width of 375 px the page did not scroll sideways: each of the two tables scrolls inside its own region. A failed render cannot be brought about with the page's own controls, so that path was read in `main.mjs` and, in those runs, not run in a browser.

After a later change (an option that is not valid is named in the status line, with the browser's reason, and the focus is left where it is) the page was run in Chromium 156 again, from the keyboard. With 1.5 typed as the seed and Tab pressed, the focus moved on to the sample rate and the status line named the seed and the reason; the species could then be changed with the arrow keys while the focus stayed on it; and a whole seed composed the piece again.

After its last change (the `AudioContext` is made inside the part of `render` that reports an error) the page was run in Chromium 156 once more. It composed on load (256 notes, 54 continuous layers, 67 score rows) with no console message. With the browser's `AudioContext` replaced by hand by one that throws an error with the message `The audio device could not be opened`, pressing Render put that message in the status line after `Error:`, gave the options back, hid the progress bar and left Render usable. That failure comes before the worker is asked to render, so the run shows only that the page reports such an error and gives its controls back; that the worker ends after a render that failed in the worker is still read from `main.mjs` only. With the browser's own `AudioContext` back, the 11,025 Hz preview rendered in 5.1 s, played with its clock running and the first movement marked, and stopped.

The sound has not been reviewed through the page, and other browsers, phones and screen readers were not tried.
