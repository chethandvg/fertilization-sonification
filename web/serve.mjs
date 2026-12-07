// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// Serves the example page on this computer only: modules, workers and WebAssembly need http and the
// right Content-Type. It serves the page's folder, the browser build of the package and the licence
// texts, and nothing else of the repository, and it answers only a request whose Host header is
// localhost or 127.0.0.1 with its port. No dependencies.
//
//   node web/serve.mjs [port]      then open http://localhost:8000/web/

import { createReadStream, realpathSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, relative, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

// The repository's folder, as the file system itself spells it (fileFor compares with that).
const ROOT = realpathSync.native(fileURLToPath(new URL("..", import.meta.url)));
// What the page loads: its own folder, the browser build of the package and the two licence texts it
// links to. A name that ends in a slash is a folder. The rest of the repository's folder (git's own
// files, the sources, build outputs, the tool's output, local files) is not served.
const SERVED = ["web/", "bindings/wasm/pkg/web/", "LICENSES/", "LICENSE"];
const TEXT = "text/plain; charset=utf-8";
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".csv": "text/csv; charset=utf-8",
  ".wav": "audio/wav",
};

/**
 * Whether a request's Host header names this computer at the port it came in on. A page of another
 * site whose name was pointed at 127.0.0.1 (DNS rebinding) asks under that site's name, and gets
 * nothing. The header's own text is compared, in any letter case, with the two forms a browser
 * sends: nothing else that could be read as one of the two names passes (no user name before the
 * host, no path after the port, no other way to write the address), and neither does a request
 * with no Host header or with more than one. `hosts` is the list of the request's Host headers.
 */
function local(hosts, port) {
  const names = port === 80 ? ["localhost", "127.0.0.1"] : [`localhost:${port}`, `127.0.0.1:${port}`];
  return hosts?.length === 1 && names.includes(hosts[0].toLowerCase());
}

/**
 * The path a request asks for, without its query, or null for an address that names no path here:
 * one that cannot be read as an address, one that starts with two slashes, which a browser would
 * read as another host's if it came back in a redirect, and one with a backslash before its query,
 * which the URL parser below would read as a slash in the path (a browser writes the slash itself
 * before it sends). A backslash in the query is left alone, as the parser leaves it.
 */
function pathOf(address) {
  if (address.split("?", 1)[0].includes("\\")) return null;
  try {
    const { pathname } = new URL(`http://localhost${address}`);
    return pathname.startsWith("//") ? null : pathname;
  } catch {
    return null;
  }
}

/** The file a request path names, if it is one of SERVED, or null. A folder gives its index.html. */
function fileFor(path) {
  try {
    const decoded = decodeURIComponent(path);
    // Nor is an encoded backslash a separator. Windows would read it as one, so "/web%5Cmain.mjs"
    // would name a served file there and no file on Linux: it names none here.
    if (decoded.includes("\\")) return null;
    const file = join(ROOT, decoded);
    // The path below the repository's root. One that leaves the repository starts with "..", or with
    // another drive's letter, so it is none of SERVED.
    const below = relative(ROOT, file).split(sep).join("/");
    if (!SERVED.some((name) => (name.endsWith("/") ? `${below}/`.startsWith(name) : below === name))) return null;
    const found = statSync(file).isDirectory() ? join(file, "index.html") : file;
    // The path must be the file system's own path of the file. A file system that ignores letter case,
    // as on Windows, also opens a file under its name in other letter case, and Windows under other
    // spellings still: those are not found, as on Linux. Nor is a file behind a symbolic link or a
    // junction, whose own path is another.
    return statSync(found).isFile() && realpathSync.native(found) === found ? found : null;
  } catch {
    return null; // no such file, or a path that cannot be decoded
  }
}

/** Starts the server on `port` (0 picks a free one); resolves with it once it listens. */
export function serve(port = 8000) {
  const server = createServer((request, response) => {
    const refuse = (status, why) => response.writeHead(status, { "Content-Type": TEXT }).end(`${why}\n`);
    if (!local(request.headersDistinct.host, request.socket.localPort)) {
      refuse(403, "This server answers only as localhost or 127.0.0.1");
      return;
    }
    const pathname = pathOf(request.url);
    const file = pathname && fileFor(pathname);
    if (!file || !["GET", "HEAD"].includes(request.method)) {
      refuse(file ? 405 : 404, file ? "Method not allowed" : "Not found");
      return;
    }
    if (file.endsWith("index.html") && !/(\/|index\.html)$/.test(pathname)) {
      // A folder asked for without its last slash: the page's relative addresses need it.
      response.writeHead(301, { Location: `${pathname}/` }).end();
      return;
    }
    response.writeHead(200, { "Content-Type": TYPES[extname(file)] ?? TEXT, "Cache-Control": "no-store" });
    if (request.method === "HEAD") response.end();
    else createReadStream(file).pipe(response);
  });
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => resolve(server));
  });
}

// Run as a program (not imported by the tests): serve until stopped.
if (process.argv[1] && pathToFileURL(realpathSync(process.argv[1])).href === import.meta.url) {
  const server = await serve(Number(process.argv[2] ?? 8000));
  console.log(`Serving the example page at http://localhost:${server.address().port}/web/ (Ctrl+C stops it)`);
}
