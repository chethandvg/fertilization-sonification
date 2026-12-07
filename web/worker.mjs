// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// The example page's worker: it loads the WebAssembly package and answers the page's requests,
// so that composing and rendering never block the page.

import init, * as api from "../bindings/wasm/pkg/web/fertilization_sonification_wasm.js";
import { answer, failure } from "./genesis.mjs";

const ready = init();

self.onmessage = async ({ data: request }) => {
  try {
    await ready;
    const reply = answer(api, request);
    // The WAV file is handed over, not copied.
    self.postMessage({ id: request.id, ...reply }, reply.wav ? [reply.wav.buffer] : []);
  } catch (error) {
    self.postMessage({ id: request.id, error: failure(error) });
  }
};
