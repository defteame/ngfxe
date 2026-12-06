// SPDX-License-Identifier: MPL-2.0
// The reload event stream (`GET /api/events`): `hello` on connecting, `reload` after each new reading. Each stream
// holds a connection, so their number is capped.

import type { IncomingMessage, ServerResponse } from "node:http";

import { problem } from "./bodies.ts";

const STREAMS = 64;

export class Events {
  private readonly streams = new Set<ServerResponse>();
  private readonly beat: NodeJS.Timeout;

  constructor() {
    // a periodic comment line keeps proxies from dropping an idle stream
    this.beat = setInterval(() => {
      for (const res of this.streams) res.write(": still here\n\n");
    }, 25_000);
    this.beat.unref();
  }

  /** Opens a stream, its first event `hello` with `data`; 503 when 64 are open. */
  open(req: IncomingMessage, res: ServerResponse, data: unknown): void {
    if (this.streams.size >= STREAMS) {
      problem(res, 503, `${STREAMS} pages already follow the catalog's changes: close one, or reload this page later`);
      return;
    }
    res.writeHead(200, {
      "Content-Type": "text/event-stream",
      "Cache-Control": "no-store",
      Connection: "keep-alive",
      "X-Accel-Buffering": "no",
    });
    res.write(`event: hello\ndata: ${JSON.stringify(data)}\n\n`);
    this.streams.add(res);
    req.on("close", () => this.streams.delete(res));
  }

  /** Tells every open stream of a new reading. */
  announce(data: unknown): void {
    for (const res of this.streams) res.write(`event: reload\ndata: ${JSON.stringify(data)}\n\n`);
  }

  close(): void {
    clearInterval(this.beat);
    for (const res of this.streams) res.end();
    this.streams.clear();
  }
}
