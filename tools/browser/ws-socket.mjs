// SPDX-License-Identifier: MPL-2.0
// The client's end of a WebSocket (RFC 6455) to a browser on this machine, for text messages, with a fresh random mask
// on every frame. Node 22's built-in WebSocket takes its masks from a store of 16386 random bytes, four at a time: the
// end of that store is never met exactly, so every frame after a process's 4097th goes out with the mask 0. Chrome
// reads such frames; Firefox closes the connection at the first one (code 1006), which ended a run over WebDriver BiDi
// after some ten minutes. `./ws-rpc.mjs` drives it as it does the built-in one: `onopen`, `onmessage`, `onerror`,
// `onclose`, `send` and `close`.
import { createHash, randomBytes } from "node:crypto";
import { request } from "node:http";

const TEXT = 1;
const CLOSE = 8;
const PING = 9;
const PONG = 10;

/// Four random bytes, never all 0.
function freshMask() {
  const m = randomBytes(4);
  m[0] ||= 1;
  return m;
}

/// One whole frame from the client, masked.
export function frame(opcode, payload, mask = freshMask()) {
  const n = payload.length;
  const head = n < 126 ? 2 : n < 65536 ? 4 : 10;
  const out = Buffer.allocUnsafe(head + 4 + n);
  out[0] = 0x80 | opcode;
  if (head === 2) {
    out[1] = 0x80 | n;
  } else if (head === 4) {
    out[1] = 0x80 | 126;
    out.writeUInt16BE(n, 2);
  } else {
    out[1] = 0x80 | 127;
    out.writeBigUInt64BE(BigInt(n), 2);
  }
  mask.copy(out, head);
  for (let i = 0, at = head + 4; i < n; i++) out[at + i] = payload[i] ^ mask[i & 3];
  return out;
}

/// The server's frames out of the stream's pieces, however they are cut: `push(piece)` gives each whole frame as
/// `{ fin, opcode, payload }`.
export class Frames {
  constructor() {
    this.pieces = [];
    this.have = 0;
    this.need = 2;
  }

  *push(piece) {
    this.pieces.push(piece);
    this.have += piece.length;
    // the pieces are joined only once a frame's next part is whole: a long message comes in many
    while (this.have >= this.need) {
      const all = this.pieces.length === 1 ? this.pieces[0] : Buffer.concat(this.pieces);
      this.pieces = [all];
      const short = all[1] & 0x7f;
      const head = short < 126 ? 2 : short === 126 ? 4 : 10;
      if (all.length < head) {
        this.need = head;
        continue;
      }
      const n = head === 2 ? short : head === 4 ? all.readUInt16BE(2) : Number(all.readBigUInt64BE(2));
      if (all.length < head + n) {
        this.need = head + n;
        continue;
      }
      const rest = all.subarray(head + n);
      this.pieces = rest.length > 0 ? [rest] : [];
      this.have = rest.length;
      this.need = 2;
      yield { fin: (all[0] & 0x80) !== 0, opcode: all[0] & 0x0f, payload: all.subarray(head, head + n) };
    }
  }
}

export class WsSocket {
  /// `url`: `ws://…`, connected at once; the handlers are set by the caller in the same turn.
  constructor(url) {
    this.onopen = this.onmessage = this.onerror = this.onclose = null;
    this.socket = null;
    /// The close frame's code once one came; 1006 when the connection ended without one.
    this.code = 1006;
    this.reason = "";
    this.ended = false;
    this.closing = false;
    const at = new URL(url);
    const key = randomBytes(16).toString("base64");
    const accept = createHash("sha1").update(`${key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest("base64");
    const req = request({
      host: at.hostname,
      port: at.port || 80,
      path: at.pathname + at.search,
      agent: false,
      headers: {
        Connection: "Upgrade",
        Upgrade: "websocket",
        "Sec-WebSocket-Key": key,
        "Sec-WebSocket-Version": "13",
      },
    });
    req.on("error", (e) => this.fail(e));
    req.on("response", (r) => {
      r.resume();
      this.fail(new Error(`the server answered ${r.statusCode}, not with a WebSocket`));
    });
    req.on("upgrade", (r, socket, first) => {
      if (r.headers["sec-websocket-accept"] !== accept) {
        socket.destroy();
        this.fail(new Error("the server's answer is not to this handshake"));
        return;
      }
      this.socket = socket;
      socket.setNoDelay(true);
      socket.on("error", (e) => this.onerror?.({ message: e.message, error: e }));
      socket.on("close", () => this.end());
      this.onopen?.({});
      const frames = new Frames();
      const parts = [];
      const read = (piece) => {
        for (const f of frames.push(piece)) this.heard(f, parts);
      };
      if (first.length > 0) read(first);
      socket.on("data", read);
    });
    req.end();
  }

  heard({ fin, opcode, payload }, parts) {
    if (opcode === PING) {
      this.write(PONG, payload);
    } else if (opcode === CLOSE) {
      this.code = payload.length >= 2 ? payload.readUInt16BE(0) : 1005;
      this.reason = payload.subarray(2).toString("utf8");
      if (!this.closing) this.write(CLOSE, payload.subarray(0, 2));
      this.closing = true;
      // both ends have said it: gone as soon as the answer is out, whether or not the server lets go
      this.socket.end(() => this.socket.destroy());
    } else if (opcode !== PONG) {
      parts.push(payload);
      if (!fin) return;
      const data = (parts.length === 1 ? payload : Buffer.concat(parts)).toString("utf8");
      parts.length = 0;
      this.onmessage?.({ data });
    }
  }

  write(opcode, payload) {
    if (this.socket && !this.socket.destroyed && this.socket.writable) this.socket.write(frame(opcode, payload));
  }

  /// Sends a text. After the connection's end it is dropped, as the built-in one drops it; before its start it throws.
  send(text) {
    if (!this.socket && !this.ended) throw new Error("the WebSocket is not open yet");
    if (!this.closing) this.write(TEXT, Buffer.from(text, "utf8"));
  }

  /// Asks for the end; a server that doesn't answer within two seconds is left.
  close() {
    if (this.closing || this.ended) return;
    this.closing = true;
    if (!this.socket) return;
    this.write(CLOSE, Buffer.from([0x03, 0xe8]));
    setTimeout(() => this.socket.destroy(), 2000).unref();
  }

  fail(error) {
    if (this.ended) return;
    this.onerror?.({ message: error.message, error });
    this.end();
  }

  end() {
    if (this.ended) return;
    this.ended = true;
    this.onclose?.({ code: this.code, reason: this.reason, wasClean: this.code !== 1006 });
  }
}
