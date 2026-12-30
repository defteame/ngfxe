// SPDX-License-Identifier: MPL-2.0
// Tests of the BiDi driver's own WebSocket (`./ws-socket.mjs`) against a server of the test's: a connection far past the
// frame at which Node's built-in one runs out of masks, messages of every length however they are cut, and each way a
// connection ends.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { test } from "node:test";

import { Bidi } from "./bidi.mjs";
import { frame, Frames, WsSocket } from "./ws-socket.mjs";

/// A server's frame: no mask; `fin` false for a message's part.
function plain(opcode, payload, fin = true) {
  const n = payload.length;
  const head = Buffer.alloc(n < 126 ? 2 : n < 65536 ? 4 : 10);
  head[0] = (fin ? 0x80 : 0) | opcode;
  head[1] = n < 126 ? n : n < 65536 ? 126 : 127;
  if (head.length === 4) head.writeUInt16BE(n, 2);
  if (head.length === 10) head.writeBigUInt64BE(BigInt(n), 2);
  return Buffer.concat([head, payload]);
}

/// The client's frames as the server reads them: the masks taken off, each frame's mask beside it.
function* unmasked(state, piece) {
  state.rest = Buffer.concat([state.rest ?? Buffer.alloc(0), piece]);
  for (;;) {
    const b = state.rest;
    if (b.length < 2) return;
    const short = b[1] & 0x7f;
    const head = short < 126 ? 2 : short === 126 ? 4 : 10;
    if (b.length < head + 4) return;
    const n = head === 2 ? short : head === 4 ? b.readUInt16BE(2) : Number(b.readBigUInt64BE(2));
    if (b.length < head + 4 + n) return;
    const mask = b.subarray(head, head + 4);
    const payload = Buffer.from(b.subarray(head + 4, head + 4 + n)).map((x, i) => x ^ mask[i & 3]);
    state.rest = b.subarray(head + 4 + n);
    yield { masked: (b[1] & 0x80) !== 0, mask: mask.readUInt32BE(0), opcode: b[0] & 0x0f, payload };
  }
}

/// A WebSocket server that hands every frame to `heard(frame, socket)`; as Firefox does, it drops the connection at a
/// frame with no mask or the mask 0.
async function server(t, heard, answer = (key) => key) {
  const s = createServer((_, r) => r.writeHead(404).end());
  const open = new Set();
  s.on("upgrade", (q, socket) => {
    open.add(socket);
    socket.on("error", () => {});
    const key = `${answer(q.headers["sec-websocket-key"])}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`;
    const accept = createHash("sha1").update(key).digest("base64");
    socket.write(
      `HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`,
    );
    const state = {};
    socket.on("data", (d) => {
      for (const f of unmasked(state, d)) {
        if (!f.masked || f.mask === 0) return socket.destroy();
        heard(f, socket);
      }
    });
  });
  await new Promise((ok) => s.listen(0, "127.0.0.1", ok));
  t.after(() => {
    for (const x of open) x.destroy();
    s.close();
  });
  return `ws://127.0.0.1:${s.address().port}/session`;
}

test("a BiDi connection lasts past the frame at which the built-in WebSocket's masks run out", async (t) => {
  const url = await server(t, (f, socket) => {
    if (f.opcode !== 1) return;
    const { id, params } = JSON.parse(f.payload.toString("utf8"));
    socket.write(plain(1, Buffer.from(JSON.stringify({ type: "success", id, result: params }))));
  });
  const bidi = await new Bidi(url).open();
  for (let n = 0; n < 9000; n++) assert.equal((await bidi.send("script.evaluate", { n })).n, n);
  bidi.close();
});

test("messages of every length arrive whole both ways, whatever pieces the server cuts them into", async (t) => {
  const url = await server(t, (f, socket) => {
    if (f.opcode !== 1) return;
    // the answer in three parts, with a ping between two of them
    const [a, b] = [Math.floor(f.payload.length / 3), Math.floor(f.payload.length / 2)];
    socket.write(plain(1, f.payload.subarray(0, a), false));
    socket.write(plain(9, Buffer.from("still there?")));
    socket.write(plain(0, f.payload.subarray(a, b), false));
    socket.write(plain(0, f.payload.subarray(b)));
  });
  const ws = new WsSocket(url);
  await new Promise((ok) => (ws.onopen = ok));
  for (const n of [0, 1, 125, 126, 65535, 65536, 300000]) {
    const text = "é€x".repeat(Math.ceil(n / 6)).slice(0, n);
    const back = new Promise((ok) => (ws.onmessage = ok));
    ws.send(text);
    assert.equal((await back).data, text);
  }
  ws.close();
});

test("frames come out whole from single bytes and from several at once", () => {
  const all = Buffer.concat([plain(1, Buffer.from("a")), plain(1, Buffer.alloc(200, 98)), plain(1, Buffer.alloc(0))]);
  const bytes = new Frames();
  const one = [...all].flatMap((x) => [...bytes.push(Buffer.from([x]))].map((f) => f.payload.length));
  assert.deepEqual(one, [1, 200, 0]);
  assert.deepEqual(
    [...new Frames().push(all)].map((f) => f.payload.length),
    [1, 200, 0],
  );
});

test("a frame's mask is on its payload and in its head", () => {
  assert.equal(
    frame(1, Buffer.from("Hello"), Buffer.from([0x37, 0xfa, 0x21, 0x3d])).toString("hex"),
    "818537fa213d7f9f4d5158",
  );
});

test("each end says how it came: the server's close, a cut connection, a refused handshake, no server", async (t) => {
  const ended = (url, then = () => {}) =>
    new Promise((ok) => {
      const heard = [];
      const ws = new WsSocket(url);
      ws.onopen = () => then(ws);
      ws.onerror = (e) => heard.push(e.message);
      ws.onclose = (e) => ok({ ...e, heard });
    });
  const told = await server(t, (f, socket) => {
    if (f.opcode === 1) socket.write(plain(8, Buffer.concat([Buffer.from([0x03, 0xe9]), Buffer.from("going")])));
  });
  const { heard: none, ...polite } = await ended(told, (ws) => ws.send("x"));
  assert.deepEqual([polite, none], [{ code: 1001, reason: "going", wasClean: true }, []]);
  const cut = await server(t, (_, socket) => socket.destroy());
  assert.equal((await ended(cut, (ws) => ws.send("x"))).code, 1006);
  const asked = await server(t, (f, socket) => {
    if (f.opcode === 8) socket.end(plain(8, f.payload));
  });
  assert.equal((await ended(asked, (ws) => ws.close())).code, 1000);
  const wrong = await ended(
    await server(
      t,
      () => {},
      () => "another",
    ),
  );
  assert.deepEqual([wrong.code, wrong.heard], [1006, ["the server's answer is not to this handshake"]]);
  const s = createServer((_, r) => r.writeHead(404).end());
  await new Promise((ok) => s.listen(0, "127.0.0.1", ok));
  const refused = await ended(`ws://127.0.0.1:${s.address().port}/`);
  assert.deepEqual(refused.heard, ["the server answered 404, not with a WebSocket"]);
  const { port } = s.address();
  await new Promise((ok) => s.close(ok));
  assert.match((await ended(`ws://127.0.0.1:${port}/`)).heard[0], /ECONNREFUSED/);
});
