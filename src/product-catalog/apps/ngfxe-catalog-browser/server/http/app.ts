// SPDX-License-Identifier: MPL-2.0
// The HTTP server (Node's `http`): the catalog as JSON, its pictures and files, the page, and a reload event stream
// (`routes.ts`). **Read-only**: GET and HEAD only, and no file is opened for writing.
//
// **Every answer** carries a CSP that allows this server alone, `nosniff`, no referrer, and
// `Cross-Origin-Resource-Policy: same-origin`. **The `Host` header must name this computer** (localhost, 127.0.0.1,
// [::1] or an allowed name), so another site's page cannot reach the server through a DNS name it controls.

import { type IncomingMessage, type Server, type ServerResponse, createServer } from "node:http";

import type { Reload } from "../../src/model/wire.ts";
import type { Catalog, Reading } from "../catalog/catalog.ts";
import type { Config } from "../config.ts";
import { Bodies, problem, send } from "./bodies.ts";
import { Events } from "./events.ts";
import { page } from "./files.ts";
import { type Context, isSegment, route } from "./routes.ts";

const CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self'",
  // the lists position rows with style attributes (virtual list offsets, column widths)
  "style-src-attr 'unsafe-inline'",
  "img-src 'self' data:",
  "font-src 'self'",
  "connect-src 'self'",
  "frame-ancestors 'none'",
  "base-uri 'none'",
  "form-action 'none'",
].join("; ");

/** The first segments of the server's own routes; any other path is the page's. */
const OWN = new Set(["api", "photo", "file", "original"]);

export interface App {
  server: Server;
  /** Builds a new reading's index, then tells every open page of it. */
  publish: (reading: Reading) => Promise<void>;
  /** The handler for requests outside the server's own routes (Vite's, with `--dev`). */
  fallthrough: ((req: IncomingMessage, res: ServerResponse) => void) | null;
  close: () => Promise<void>;
}

export function createApp(config: Config, catalog: Catalog): App {
  const bodies = new Bodies();
  const events = new Events();
  const verified = new Map<string, string>();
  const hosts = new Set(["localhost", "127.0.0.1", "[::1]", ...config.allowedHosts]);
  if (!["0.0.0.0", "::", ""].includes(config.host))
    hosts.add(config.host.includes(":") ? `[${config.host}]` : config.host.toLowerCase());

  const failed = (req: IncomingMessage, res: ServerResponse, e: unknown) => {
    console.error(`${req.method} ${req.url ?? ""}:`, e);
    if (!res.headersSent) problem(res, 500, "the server failed on this request (its log says why)");
    else res.destroy();
  };

  function handle(req: IncomingMessage, res: ServerResponse): void {
    if (!config.dev) res.setHeader("Content-Security-Policy", CSP);
    res.setHeader("X-Content-Type-Options", "nosniff");
    res.setHeader("Referrer-Policy", "no-referrer");
    res.setHeader("Cross-Origin-Resource-Policy", "same-origin");
    const host = (req.headers.host ?? "").toLowerCase().replace(/:\d+$/, "");
    if (!hosts.has(host)) {
      send(
        res,
        403,
        "text/plain; charset=utf-8",
        "This server answers requests addressed to this computer only (localhost).\n",
      );
      return;
    }
    if (req.method !== "GET" && req.method !== "HEAD") {
      res.setHeader("Allow", "GET, HEAD");
      problem(res, 405, "the catalog browser only reads: GET and HEAD");
      return;
    }
    let url: URL;
    let parts: string[];
    try {
      url = new URL(req.url ?? "/", "http://localhost");
      parts = url.pathname
        .split("/")
        .filter((p) => p !== "")
        .map(decodeURIComponent);
    } catch {
      problem(res, 400, "a malformed address");
      return;
    }
    if (!OWN.has(parts[0] ?? "")) {
      if (app.fallthrough !== null) app.fallthrough(req, res);
      else page(req, res, config.dist, url.pathname);
      return;
    }
    const found = parts.slice(1).every(isSegment) ? route(parts) : null;
    if (found === null) {
      problem(res, 404, parts[0] === "api" ? "no such route" : "not found");
      return;
    }
    const [handler, params] = found;
    if (parts[0] === "api") res.setHeader("Catalog-Reading", catalog.current.index.reading);
    const context: Context = {
      req,
      res,
      path: url.pathname,
      address: url.pathname + url.search,
      query: url.searchParams,
      catalog,
      bodies,
      events,
      verified,
    };
    const done = handler(context, params);
    if (done instanceof Promise) done.catch((e: unknown) => failed(req, res, e));
  }

  const app: App = {
    server: createServer((req, res) => {
      try {
        handle(req, res);
      } catch (e) {
        failed(req, res, e);
      }
    }),
    async publish(reading) {
      const { index } = reading;
      await bodies.warm(index.reading, "/api/catalog", () => index);
      // a newer reading announces itself
      if (catalog.current === reading) events.announce({ reading: index.reading } satisfies Reload);
    },
    fallthrough: null,
    async close() {
      events.close();
      await new Promise<void>((done) => {
        app.server.close(() => done());
        app.server.closeAllConnections();
      });
    },
  };
  return app;
}
