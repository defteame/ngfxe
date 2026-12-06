// SPDX-License-Identifier: MPL-2.0
// A PC tool's end of a running phone's FBUS cable or IrDA link over TCP (the web tier's through `ngfxe bridge`, the
// desktop tier's at the shell's own ports).
import { connect, createServer } from "node:net";

import { sleep } from "../../../../../tools/browser/cdp.mjs";

/** A free loopback port (a link's TCP end). */
export async function freePort() {
  return new Promise((ok) => {
    const s = createServer();
    s.listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => ok(port));
    });
  });
}

/** An FBUS frame as a PC sends it (`tests/tests/session_links.rs`'s `fbus_frame`). */
export function fbusFrame(type, block, seq) {
  const b = [...block, 0x01, seq];
  const f = [0x1e, 0x00, 0x0c, type, 0x00, b.length, ...b];
  if (b.length % 2 === 1) f.push(0);
  let e = 0;
  let o = 0;
  f.forEach((x, i) => (i % 2 === 0 ? (e ^= x) : (o ^= x)));
  return Buffer.from([...f, e, o]);
}

/** A PC tool's TCP client of a link at `port`, tried again until the link listens (`ms` at most). */
export async function tcpClient(port, ms) {
  const end = Date.now() + ms;
  for (;;) {
    try {
      return await new Promise((ok, fail) => {
        const c = connect(port, "127.0.0.1", () => ok(c));
        c.on("error", fail);
      });
    } catch (e) {
      if (Date.now() > end) throw e;
      await sleep(200);
    }
  }
}
