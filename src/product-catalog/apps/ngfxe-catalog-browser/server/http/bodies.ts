// SPDX-License-Identifier: MPL-2.0
// The answers' bodies: a plain one, a problem as JSON, and a JSON body of a reading. A reading's body is built once,
// and gzipped once, off the event loop, for a client that accepts it. Its tag is the reading's id, per encoding.

import type { IncomingMessage, ServerResponse } from "node:http";
import { promisify } from "node:util";
import { gzip } from "node:zlib";

const gzipped = promisify(gzip);

/** A body this small is sent as it is. */
const GZIP_FROM = 4096;
/** The searches kept a reading, the least recently asked dropped first. */
const SEARCHES = 32;

export function send(
  res: ServerResponse,
  status: number,
  type: string,
  body: string | Uint8Array,
  cache = "no-store",
): void {
  const bytes = typeof body === "string" ? Buffer.from(body) : body;
  res.writeHead(status, { "Content-Type": type, "Content-Length": bytes.byteLength, "Cache-Control": cache });
  res.end(res.req.method === "HEAD" ? undefined : bytes);
}

export function problem(res: ServerResponse, status: number, message: string): void {
  send(res, status, "application/json", JSON.stringify({ error: message }));
}

interface Body {
  plain: Buffer;
  gzip: Promise<Buffer> | null;
}

const zipped = (body: Body): Promise<Buffer> => (body.gzip ??= gzipped(body.plain, { level: 5 }));

/** Whether an `If-None-Match` header names `etag`. */
const matches = (header: string | undefined, etag: string): boolean =>
  header !== undefined && (header.trim() === "*" || header.split(",").some((t) => t.trim() === etag));

/** The JSON bodies of the current reading, by key: a route's path, or a search's whole address. */
export class Bodies {
  private reading = "";
  private readonly bodies = new Map<string, Body>();
  private readonly searches = new Map<string, Body>();

  private body(reading: string, key: string, make: () => unknown, search: boolean): Body {
    if (reading !== this.reading) {
      this.reading = reading;
      this.bodies.clear();
      this.searches.clear();
    }
    const kept = search ? this.searches : this.bodies;
    let body = kept.get(key);
    if (body === undefined) {
      body = { plain: Buffer.from(JSON.stringify(make())), gzip: null };
      if (search && kept.size >= SEARCHES) kept.delete(kept.keys().next().value ?? "");
    } else kept.delete(key);
    kept.set(key, body);
    return body;
  }

  /** Builds a body and its gzip ahead of the first request. */
  async warm(reading: string, key: string, make: () => unknown): Promise<void> {
    const body = this.body(reading, key, make, false);
    if (body.plain.byteLength > GZIP_FROM) await zipped(body);
  }

  /** Sends the body of `key` for `reading`, or 304 where the client holds it. */
  async json(
    req: IncomingMessage,
    res: ServerResponse,
    reading: string,
    key: string,
    make: () => unknown,
    search = false,
  ): Promise<void> {
    const body = this.body(reading, key, make, search);
    const gzip = (req.headers["accept-encoding"] ?? "").includes("gzip") && body.plain.byteLength > GZIP_FROM;
    const etag = gzip ? `"${reading}-gz"` : `"${reading}"`;
    res.setHeader("ETag", etag);
    res.setHeader("Vary", "Accept-Encoding");
    if (matches(req.headers["if-none-match"], etag)) {
      res.writeHead(304, { "Cache-Control": "no-cache" });
      res.end();
      return;
    }
    const bytes = gzip ? await zipped(body) : body.plain;
    if (gzip) res.setHeader("Content-Encoding", "gzip");
    send(res, 200, "application/json", bytes, "no-cache");
  }
}
