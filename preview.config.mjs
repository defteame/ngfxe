// SPDX-License-Identifier: MPL-2.0
// Serves `cargo xtask web`'s output as the hosted site does (`npm run preview` at the root): the app at /app/, the
// firmware studio at /studio/, `@ngfxe/core`'s demo at /core/ and the landing site at /site/, on one origin with a
// fixed port, http://127.0.0.1:8431, since browser storage (a kept phone, the theme) is per origin.
//
// Each answer gets the nearest folder's `_headers`, which `cargo xtask web` renders from the site policy
// (`ngfxe_site_policy`), as a static host applies them (tools/browser/site-headers.mjs). An unknown path is a 404; a
// folder without its slash is redirected to it; `localhost` is redirected to `127.0.0.1`; Vite refuses other host
// names (`allowedHosts`, against DNS rebinding). `/app/clear-data` clears the origin's storage for the app's own
// request (*Clear all data*), as the hosted app's Worker does.
//
//   npm run preview                          # target/web on http://127.0.0.1:8431/app/, /studio/ and /site/
//   NGFXE_WEB_DIST=DIR                       # another build
//   NGFXE_IMAGES_DIR=DIR                     # a published images folder at /images/ (byte ranges), the app's registry
//                                            # when its env.json names none
//   NGFXE_PREVIEW_PORT=N                     # another port
//   NGFXE_SITE_OVERLAY=DIR|none              # files laid over the build (default: the build's .local-site, with the
//                                            # local env.json and _headers; none: the build alone)
//   NGFXE_PREVIEW_PARENT=PID                 # stop when that process exits
import { createReadStream, existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { defineConfig } from "vite";

import { siteHeaders } from "./tools/browser/site-headers.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const site = resolve(here, process.env.NGFXE_WEB_DIST ?? "target/web");
const given = process.env.NGFXE_SITE_OVERLAY ?? "";
const overlay = given === "none" ? null : given !== "" ? resolve(given) : join(site, ".local-site");
const images = process.env.NGFXE_IMAGES_DIR ? resolve(process.env.NGFXE_IMAGES_DIR) : null;
const port = Number(process.env.NGFXE_PREVIEW_PORT ?? "8431");

const TYPES = {
  ".json": "application/json",
  ".gz": "application/gzip",
  ".js": "text/javascript",
  ".html": "text/html; charset=utf-8",
};

/** The headers for `path`: the nearest folder's `_headers`, the overlay's before the build's. */
const headersFor = siteHeaders(site, overlay);

/** A file as it is, with byte ranges (`Range: bytes=N-[M]`) and no content coding. */
function sendFile(req, res, file) {
  const size = statSync(file).size;
  res.setHeader("Content-Type", TYPES[extname(file)] ?? "application/octet-stream");
  res.setHeader("Accept-Ranges", "bytes");
  res.setHeader("Cache-Control", "no-cache");
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? "");
  let [start, end] = [0, size - 1];
  if (range) {
    start = Number(range[1]);
    end = range[2] === "" ? size - 1 : Math.min(Number(range[2]), size - 1);
    if (start >= size || start > end) {
      res.writeHead(416, { "Content-Range": `bytes */${size}` }).end();
      return;
    }
    res.writeHead(206, { "Content-Range": `bytes ${start}-${end}/${size}`, "Content-Length": end - start + 1 });
  } else {
    res.writeHead(200, { "Content-Length": size });
  }
  if (req.method === "HEAD") res.end();
  else createReadStream(file, { start, end }).pipe(res);
}

/** A file under `base` at `rel`, or null (never above it). */
function under(base, rel) {
  const f = resolve(base, `.${rel}`);
  return f.startsWith(base + sep) && existsSync(f) && statSync(f).isFile() ? f : null;
}

/** Sets the policy's headers on `res`; nothing the static server sets later (a page's `Cache-Control`) replaces
 *  them. */
function policy(res, headers) {
  const ours = new Set(Object.keys(headers).map((k) => k.toLowerCase()));
  const setHeader = res.setHeader.bind(res);
  const writeHead = res.writeHead.bind(res);
  for (const [k, v] of Object.entries(headers)) setHeader(k, v);
  res.setHeader = (k, v) => (ours.has(String(k).toLowerCase()) ? res : setHeader(k, v));
  res.writeHead = (code, ...rest) => {
    const at = rest.findIndex((r) => typeof r === "object" && r !== null && !Array.isArray(r));
    if (at >= 0) {
      rest[at] = Object.fromEntries(Object.entries(rest[at]).filter(([k]) => !ours.has(k.toLowerCase())));
    }
    return writeHead(code, ...rest);
  };
}

/** The app's `env.json` (the overlay's `file`, else a local one) with `"registry": "/images/"` added when it names
 *  none. */
function sendEnv(res, file) {
  const env = file ? JSON.parse(readFileSync(file, "utf8")) : { schema: "ngfxe.env/1", env: "local" };
  if (env.registry === undefined && env.images === undefined) env.registry = "/images/";
  const body = Buffer.from(`${JSON.stringify(env, null, 2)}\n`);
  res.writeHead(200, {
    "Content-Type": "application/json",
    "Content-Length": body.length,
    "Cache-Control": "no-cache",
  });
  res.end(body);
}

function sitePlugin() {
  return {
    name: "ngfxe-site",
    configurePreviewServer(server) {
      const parent = Number(process.env.NGFXE_PREVIEW_PARENT ?? "0");
      if (parent > 0) {
        setInterval(() => {
          try {
            process.kill(parent, 0);
          } catch {
            process.exit(0);
          }
        }, 1000).unref();
      }
      server.middlewares.use((req, res, next) => {
        if (/^localhost(:\d+)?$/i.test(req.headers.host ?? "")) {
          res.writeHead(308, { Location: `http://127.0.0.1:${port}${req.url ?? "/"}` }).end();
          return;
        }
        let path;
        try {
          path = decodeURIComponent(new URL(req.url ?? "/", "http://127.0.0.1").pathname);
        } catch {
          res.writeHead(400).end();
          return;
        }
        policy(res, headersFor(path));
        // a static host never serves `_headers` or a dot folder
        if (path.endsWith("/_headers") || path.split("/").some((p) => p === ".." || p.startsWith("."))) {
          res.writeHead(404).end("no such file");
          return;
        }
        if (images && path.startsWith("/images/")) {
          const f = under(images, path.slice("/images".length));
          if (f) sendFile(req, res, f);
          else res.writeHead(404).end("no such file");
          return;
        }
        // *Clear all data*'s last step, as the app's Worker answers it (`deploy/workers/app/worker.mjs`'s `clearData`)
        if (path === "/app/clear-data") {
          const own = req.headers["x-ngfxe-clear"] === "storage";
          const from = req.headers["sec-fetch-site"];
          if (req.method !== "POST") res.writeHead(405, { Allow: "POST" }).end("method not allowed");
          else if (!own || (from !== undefined && from !== "same-origin")) res.writeHead(403).end("refused");
          else res.writeHead(204, { "Clear-Site-Data": '"storage"', "Cache-Control": "no-store" }).end();
          return;
        }
        if (images && path === "/app/env.json") {
          sendEnv(res, overlay && under(overlay, path));
          return;
        }
        const own = overlay && under(overlay, path);
        if (own) {
          sendFile(req, res, own);
          return;
        }
        const dir = resolve(site, `.${path}`);
        if (!path.endsWith("/") && dir.startsWith(site) && existsSync(dir) && statSync(dir).isDirectory()) {
          res.writeHead(301, { Location: `${path}/` }).end();
          return;
        }
        next();
      });
    },
  };
}

export default defineConfig({
  root: here,
  publicDir: false,
  appType: "mpa",
  build: { outDir: site },
  plugins: [sitePlugin()],
  // no CORS, as on the hosted site
  preview: { host: "127.0.0.1", port, strictPort: true, cors: false },
});
