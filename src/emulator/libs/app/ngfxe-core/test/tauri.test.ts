// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
// The emulator's desktop transport (../src/desktop-transport.ts over `@ngfxe/host-web`'s `tauri`) over Tauri's mocked
// IPC: `createCore` takes it inside the desktop's web view; the envelopes go out in order, one call in flight at a
// time, the rest with the next; the core's envelopes come back on the channel as the worker's do, and its frames are
// taken as pictures; the channel's messages are taken in the order the core numbered them, and one it loses on the way
// holds back nothing after it for long; the core's bytes are read in each form Tauri delivers them in (a buffer, a view
// of one, an array of numbers), and a message that is neither bytes nor an envelope is counted and its shape kept,
// never its contents.

import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test } from "vitest";

import { createCore, inDesktop, WEB_DEFAULT_KEYS } from "../src/index.ts";
import { PROTOCOL } from "../src/generated/protocol.ts";
import { DesktopTransport } from "../src/desktop-transport.ts";
import { bytesOf, CHANNEL_GAP_MS, SHAPES_KEPT } from "@ngfxe/host-web/tauri";

interface Internals {
  runCallback(id: number, data: unknown): void;
}

/** The mocked IPC: what the page posted, and a way to answer on its channel. */
function fakeDesktop() {
  const posted: { type: string }[][] = [];
  /** Each command's request id, by the command's type (the latest of each). */
  const reqs = new Map<string, number>();
  let channel: number | null = null;
  let index = 0;
  let release: (() => void) | null = null;
  let hold = false;
  mockIPC(async (cmd, args) => {
    const a = args as { channel?: { id: number }; envelopes?: { command: { type: string }; req?: number }[] };
    if (cmd === "core_start") {
      channel = a.channel?.id ?? null;
      return null;
    }
    if (cmd === "core_post") {
      posted.push((a.envelopes ?? []).map((e) => e.command));
      for (const e of a.envelopes ?? []) if (e.req !== undefined) reqs.set(e.command.type, e.req);
      if (hold) await new Promise<void>((ok) => (release = ok));
      return null;
    }
    throw new Error(`no such command: ${cmd}`);
  });
  const sendAt = (at: number, message: unknown) => {
    if (channel === null) throw new Error("no channel yet");
    (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__.runCallback(channel, {
      message,
      index: at,
    });
  };
  const send = (message: unknown) => {
    sendAt(index++, message);
  };
  return {
    posted,
    send,
    sendAt,
    /** A message lost on its way, as Tauri's channel can lose one: its number taken, never delivered. */
    lose: () => index++,
    /** The channel's end (its Rust side dropped), at the number it ends at. */
    end: (at: number) => {
      if (channel === null) throw new Error("no channel yet");
      (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__.runCallback(channel, {
        index: at,
        end: true,
      });
    },
    event: (event: object) => send({ protocol: PROTOCOL, event }),
    /** An answer of the latest command of type `to` (its request id beside the event). */
    answer: (to: string, event: object) => send({ protocol: PROTOCOL, event, req: reqs.get(to) }),
    hold: (h: boolean) => (hold = h),
    release: () => release?.(),
  };
}

const tick = () => new Promise((ok) => setTimeout(ok, 5));

afterEach(() => {
  clearMocks();
  delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
});

test("inside the desktop's web view the core is the desktop's, spoken to as the worker is", async () => {
  expect(inDesktop()).toBe(false);
  const d = fakeDesktop();
  expect(inDesktop()).toBe(true);
  const core = createCore({ macos: false });
  await tick();
  await tick();
  expect(d.posted.flat()[0]).toMatchObject({ type: "hello", protocol: PROTOCOL });
  d.event({
    type: "ready",
    protocol: PROTOCOL,
    version: "t",
    storage: "the desktop's folders",
    host: "the desktop app",
    capabilities: ["host_audio", "host_files"],
    unavailable: [],
  });
  d.event({ type: "keys", ...WEB_DEFAULT_KEYS });
  const r = await core.ready();
  expect(r.capabilities).toEqual(["host_audio", "host_files"]);
  core.dispose();
});

test("the envelopes go in order, one call at a time, what waits going with the next", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  const cmd = (type: string) => ({ protocol: PROTOCOL, command: { type } });
  d.hold(true);
  t.postMessage(cmd("a"));
  await tick();
  // the first call is in flight: these wait, then go together
  t.postMessage(cmd("b"));
  t.postMessage(cmd("c"));
  await tick();
  expect(d.posted.map((p) => p.map((c) => c.type))).toEqual([["a"]]);
  d.hold(false);
  d.release();
  await tick();
  expect(d.posted.map((p) => p.map((c) => c.type))).toEqual([["a"], ["b", "c"]]);
  t.close();
});

test("the core's events reach the client and its frames are pictures", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  const got: unknown[] = [];
  t.onmessage = (ev) => got.push(ev.data);
  await tick();
  d.event({ type: "notice", text: "x", error: false });
  const frame = new Uint8Array(8 + 3 * 2 * 4);
  frame.set([0x46, 0, 3, 0, 2, 0, 0, 0]);
  d.send(frame.buffer);
  expect(got).toEqual([{ protocol: PROTOCOL, event: { type: "notice", text: "x", error: false } }]);
  expect(t.pictureSize()).toEqual([3, 2]);
  // a short message is no picture
  d.send(new Uint8Array([0x46, 0, 9, 0, 9, 0, 0, 0]).buffer);
  expect(t.pictureSize()).toEqual([3, 2]);
  t.close();
});

test("a picture at the display's own size is enlarged in the canvas, and one drawn whole goes as it is", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  await tick();
  const canvas = { width: 0, height: 0, getContext: () => null };
  t.postMessage({
    protocol: PROTOCOL,
    command: { type: "display", scale: 3 },
    canvas: canvas as unknown as OffscreenCanvas,
  });
  const picture = (whole: 0 | 1, w: number, h: number) => {
    const frame = new Uint8Array(8 + w * h * 4);
    frame.set([0x46, whole, w, 0, h, 0, 0, 0]);
    d.send(frame.buffer);
  };
  picture(0, 3, 2);
  expect([canvas.width, canvas.height]).toEqual([9, 6]);
  picture(1, 12, 8);
  expect([canvas.width, canvas.height]).toEqual([12, 8]);
  expect(t.pictureSize()).toEqual([12, 8]);
  t.close();
});

test("each of a phone's displays has its own canvas, scale and picture", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  await tick();
  const canvas = () => ({ width: 0, height: 0, getContext: () => null });
  const [main, cover] = [canvas(), canvas()];
  const give = (c: object, command: object) => {
    t.postMessage({ protocol: PROTOCOL, command: { type: "display", ...command }, canvas: c as OffscreenCanvas });
  };
  const picture = (n: number, w: number, h: number) => {
    const frame = new Uint8Array(8 + w * h * 4);
    frame.set([0x46, 0, w, 0, h, 0, n, 0]);
    d.send(frame.buffer);
  };
  give(main, { scale: 3 });
  give(cover, { display: 1, scale: 1 });
  picture(0, 6, 2);
  expect([main.width, main.height, cover.width, cover.height]).toEqual([18, 6, 0, 0]);
  picture(1, 3, 3);
  expect([main.width, main.height, cover.width, cover.height]).toEqual([18, 6, 3, 3]);
  expect([t.pictureSize(), t.pictureSize(1), t.pictureSize(2)]).toEqual([[6, 2], [3, 3], null]);
  // a canvas given anew takes the display's newest picture at once
  const next = canvas();
  give(next, { display: 1, scale: 2 });
  expect([next.width, next.height, cover.width]).toEqual([6, 6, 3]);
  t.close();
});

/** A blob message (the transport's head): the envelope's JSON, then the bytes. */
function blobMessage(envelope: object, bytes: Uint8Array): ArrayBuffer {
  const json = new TextEncoder().encode(JSON.stringify(envelope));
  const m = new Uint8Array(8 + json.length + bytes.length);
  m.set([0x42, 0, 0, 0, json.length & 0xff, (json.length >> 8) & 0xff, (json.length >> 16) & 0xff, 0]);
  m.set(json, 8);
  m.set(bytes, 8 + json.length);
  return m.buffer;
}

test("an event with its bytes beside reaches the client as the worker's envelope with its blob", async () => {
  const d = fakeDesktop();
  const core = createCore({ macos: false });
  await tick();
  await tick();
  d.event({
    type: "ready",
    protocol: PROTOCOL,
    version: "t",
    storage: "s",
    host: "the desktop app",
    capabilities: ["host_dialogs", "host_files", "image_server"],
  });
  await core.ready();
  expect(core.capabilities).toEqual(["host_dialogs", "host_files", "image_server"]);
  const picture = core.skinFile("my-skin", "front.png");
  await tick();
  expect(d.posted.flat().at(-1)).toMatchObject({ type: "skin_file", id: "my-skin", file: "front.png" });
  d.send(
    blobMessage(
      { protocol: PROTOCOL, event: { type: "skin_file", id: "my-skin", file: "front.png", error: null } },
      new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
    ),
  );
  const blob = await picture;
  expect(new Uint8Array(await blob.arrayBuffer())).toEqual(new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
  core.dispose();
});

test("the host's own services go as their commands: a dialog, a folder, the devices, the DSP kept", async () => {
  const d = fakeDesktop();
  const core = createCore({ macos: false, dsp: "hle", dspFromHost: true });
  await tick();
  await tick();
  d.event({
    type: "ready",
    protocol: PROTOCOL,
    version: "t",
    storage: "s",
    host: "the desktop app",
    capabilities: ["host_capture", "host_dialogs", "host_dsp", "host_files", "image_server"],
    dsp: "lle",
  });
  await core.ready();
  // the host's kept DSP choice is followed (the page asked so)
  expect(core.dsp).toBe("lle");
  core.pick("skin_folder");
  core.openFolder("");
  core.hostCamera("OBS Virtual Camera");
  core.hostMic(null);
  core.keepDsp("hle");
  const devices = core.devices();
  const catalog = core.catalog();
  const exported = core.exportPhone("k");
  await tick();
  const sent = d.posted.flat().slice(-8);
  expect(sent).toEqual([
    { type: "pick", what: "skin_folder" },
    { type: "open_folder", key: "" },
    { type: "live_camera", name: "OBS Virtual Camera" },
    { type: "live_mic", name: null },
    { type: "dsp", dsp: "hle" },
    { type: "devices" },
    // the host's own registry: asked for with an empty one
    { type: "catalog", server: "" },
    { type: "export", key: "k" },
  ]);
  d.event({ type: "devices", cameras: ["OBS Virtual Camera"], mics: ["Microphone"], error: null });
  expect((await devices).cameras).toEqual(["OBS Virtual Camera"]);
  d.event({
    type: "catalog",
    server: "/srv/images",
    source: "/srv/images/manifest.json",
    made: "",
    summary: "",
    error: null,
    groups: [],
  });
  expect((await catalog).server).toBe("/srv/images");
  d.answer("export", { type: "saved", name: "k.zip", path: "/home/a/k.zip" });
  expect(await exported).toMatchObject({ type: "saved", path: "/home/a/k.zip" });
  core.dispose();
});

/** `p` settled within `ms`: its value, or "pending". */
async function within<T>(p: Promise<T>, ms: number): Promise<T | "pending"> {
  return Promise.race([p, new Promise<"pending">((ok) => setTimeout(() => ok("pending"), ms))]);
}

test("a message the channel loses on its way holds back nothing after it for long: the picture after it comes", async () => {
  const d = fakeDesktop();
  const core = createCore({ macos: false });
  await tick();
  await tick();
  d.event({
    type: "ready",
    protocol: PROTOCOL,
    version: "t",
    storage: "s",
    host: "the desktop app",
    capabilities: ["host_files"],
  });
  await core.ready();
  const picture = core.skinFile("my-skin", "front.png");
  await tick();
  // a picture of the LCD lost on its way (numbered, never delivered), then the skin's picture
  d.lose();
  d.send(
    blobMessage(
      { protocol: PROTOCOL, event: { type: "skin_file", id: "my-skin", file: "front.png", error: null } },
      new Uint8Array([1, 2, 3]),
    ),
  );
  // waited for a while (the lost one may yet come), then the stream goes on
  expect(await within(picture, CHANNEL_GAP_MS / 2)).toBe("pending");
  const got = await within(picture, CHANNEL_GAP_MS + 1000);
  expect(got).not.toBe("pending");
  if (got !== "pending") expect(new Uint8Array(await got.arrayBuffer())).toEqual(new Uint8Array([1, 2, 3]));
  core.dispose();
});

test("the channel's messages are taken in the order the core numbered them, and one come after it was given up is dropped", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  const got: string[] = [];
  t.onmessage = (ev) => got.push((ev.data as { event: { text: string } }).event.text);
  await tick();
  const notice = (text: string) => ({ protocol: PROTOCOL, event: { type: "notice", text, error: false } });
  // out of turn: kept until its turn
  d.sendAt(1, notice("b"));
  expect(got).toEqual([]);
  d.sendAt(0, notice("a"));
  expect(got).toEqual(["a", "b"]);
  // number 2 never comes: 3 waits, then goes
  d.sendAt(3, notice("d"));
  expect(got).toEqual(["a", "b"]);
  await new Promise((ok) => setTimeout(ok, CHANNEL_GAP_MS + 200));
  expect(got).toEqual(["a", "b", "d"]);
  expect(t.inbox.lost).toBe(1);
  // and should it come after all, it is dropped: the stream has gone past it
  d.sendAt(2, notice("c"));
  d.sendAt(4, notice("e"));
  expect(got).toEqual(["a", "b", "d", "e"]);
  t.close();
});

test("a number given up asks the core for its library again, a listing lost with it not kept stale", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  t.onmessage = () => undefined;
  await tick();
  const notice = (text: string) => ({ protocol: PROTOCOL, event: { type: "notice", text, error: false } });
  d.sendAt(0, notice("a"));
  d.sendAt(2, notice("c"));
  await tick();
  expect(d.posted.flat().map((c) => c.type)).toEqual([]);
  await new Promise((ok) => setTimeout(ok, CHANNEL_GAP_MS + 200));
  expect(t.inbox.lost).toBe(1);
  expect(d.posted.flat().map((c) => c.type)).toEqual(["refresh"]);
  t.close();
});

test("the channel's end lets its callback go, a number lost before it given up", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  const got: string[] = [];
  t.onmessage = (ev) => got.push((ev.data as { event: { text: string } }).event.text);
  await tick();
  const callbacks = (window as unknown as { __TAURI_INTERNALS__: { callbacks: Map<number, unknown> } })
    .__TAURI_INTERNALS__.callbacks;
  d.sendAt(0, { protocol: PROTOCOL, event: { type: "notice", text: "a", error: false } });
  // number 1 never comes; the channel ends at 2
  d.end(2);
  expect(callbacks.has(t.inbox.id)).toBe(true);
  await new Promise((ok) => setTimeout(ok, CHANNEL_GAP_MS + 200));
  expect(got).toEqual(["a"]);
  expect(t.inbox.lost).toBe(1);
  expect(callbacks.has(t.inbox.id)).toBe(false);
  t.close();
});

test("it counts its way for a diagnosis: the post on its way and the queue behind it, the messages dropped and lost", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  t.onmessage = () => undefined;
  const cmd = (type: string) => ({ protocol: PROTOCOL, command: { type } });
  await tick();
  expect(t.stats()).toEqual({
    lost: 0,
    malformed: 0,
    posted: 0,
    posting: null,
    queued: 0,
    arrays: 0,
    strange: 0,
    shapes: [],
  });
  // a post held in flight: counted with its envelopes, the next ones queued behind it
  d.hold(true);
  t.postMessage(cmd("a"));
  await tick();
  t.postMessage(cmd("b"));
  t.postMessage(cmd("c"));
  const held = t.stats();
  expect(held.posting).toMatchObject({ envelopes: 1 });
  expect(held.posting?.ms).toBeGreaterThanOrEqual(0);
  expect(held.queued).toBe(2);
  d.hold(false);
  d.release();
  await tick();
  expect(t.stats()).toMatchObject({ posted: 2, posting: null, queued: 0 });
  // a blob message shorter than its envelope says, and a picture of no size: dropped, counted
  d.send(new Uint8Array([0x42, 0, 0, 0, 200, 0, 0, 0, 1, 2]).buffer);
  d.send(new Uint8Array([0x46, 0, 4, 0, 4, 0, 0, 0, 9]).buffer);
  d.send(new Uint8Array([0x00, 1, 2]).buffer);
  expect(t.stats().malformed).toBe(3);
  // a number the channel lost, given up
  d.lose();
  d.event({ type: "notice", text: "after", error: false });
  await new Promise((ok) => setTimeout(ok, CHANNEL_GAP_MS + 200));
  expect(t.stats().lost).toBe(1);
  t.close();
});

test("the core's bytes are read in each form they come in: a buffer, a view of one, an array of numbers", () => {
  const bytes = [0x46, 0, 1, 0, 1, 0, 0, 0, 9, 8, 7, 6];
  const u = new Uint8Array(bytes);
  expect(bytesOf(u.buffer)).toEqual(u);
  expect(bytesOf(u)).toEqual(u);
  // a view of part of a larger buffer: its own bytes alone
  const larger = new Uint8Array([0xff, ...bytes, 0xff]);
  expect(bytesOf(new Uint8Array(larger.buffer, 1, bytes.length))).toEqual(u);
  // Tauri's postMessage way (module head): the bytes as their JSON, an array of numbers
  expect(bytesOf(bytes)).toEqual(u);
  // no bytes: an envelope, an empty array, an array with what is no byte
  expect(bytesOf({ protocol: PROTOCOL, event: { type: "notice" } })).toBeNull();
  expect(bytesOf([])).toBeNull();
  expect(bytesOf([1, 256])).toBeNull();
  expect(bytesOf([1, 2.5])).toBeNull();
  expect(bytesOf([1, "2"])).toBeNull();
  expect(bytesOf("BF")).toBeNull();
});

test("a frame and a blob that come as arrays of numbers are a picture and a skin's picture, counted", async () => {
  const d = fakeDesktop();
  const core = createCore({ macos: false });
  await tick();
  await tick();
  d.event({
    type: "ready",
    protocol: PROTOCOL,
    version: "t",
    storage: "s",
    host: "the desktop app",
    capabilities: ["host_dialogs", "host_files", "image_server"],
  });
  await core.ready();
  const picture = core.skinFile("my-skin", "front.png");
  await tick();
  const blob = new Uint8Array(
    blobMessage(
      { protocol: PROTOCOL, event: { type: "skin_file", id: "my-skin", file: "front.png", error: null } },
      new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
    ),
  );
  // the blob as its JSON: the array Tauri's postMessage way hands the page
  d.send([...blob]);
  const got = await picture;
  expect(new Uint8Array(await got.arrayBuffer())).toEqual(new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
  expect(core.transportStats()).toMatchObject({ arrays: 1, strange: 0, malformed: 0 });
  core.dispose();
});

test("a frame that comes as an array of numbers is the picture, and a view's bytes are too", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  t.onmessage = () => undefined;
  await tick();
  const frame = new Uint8Array(8 + 2 * 2 * 4);
  frame.set([0x46, 0, 2, 0, 2, 0, 0, 0]);
  d.send([...frame]);
  expect(t.pictureSize()).toEqual([2, 2]);
  const wide = new Uint8Array(8 + 4 * 1 * 4);
  wide.set([0x46, 0, 4, 0, 1, 0, 0, 0]);
  d.send(wide);
  expect(t.pictureSize()).toEqual([4, 1]);
  expect(t.stats()).toMatchObject({ arrays: 1, strange: 0, malformed: 0 });
  t.close();
});

test("a message that is neither bytes nor an envelope is counted, its shape kept and never its contents", async () => {
  const d = fakeDesktop();
  const t = new DesktopTransport();
  const handed: unknown[] = [];
  t.onmessage = (ev) => handed.push(ev.data);
  await tick();
  d.send("a secret word");
  d.send({ message: "a secret word", index: 3 });
  d.send([]);
  d.send([66, 0, 300, "x", 4, 5, 6, 7, 8, 9]);
  d.send([1.5, 2]);
  d.event({ type: "notice", text: "fine", error: false });
  const s = t.stats();
  expect(s.strange).toBe(5);
  expect(s.arrays).toBe(0);
  expect(s.shapes).toEqual([
    { type: "string", ctor: null, array: false, length: 13, keys: null, head: null },
    { type: "object", ctor: "Object", array: false, length: null, keys: ["message", "index"], head: null },
    { type: "object", ctor: "Array", array: true, length: 0, keys: null, head: [] },
    { type: "object", ctor: "Array", array: true, length: 10, keys: null, head: null },
    { type: "object", ctor: "Array", array: true, length: 2, keys: null, head: [1.5, 2] },
  ]);
  expect(JSON.stringify(s.shapes)).not.toContain("secret");
  // handed on as before: the client says what it makes of them; the envelope among them as ever
  expect(handed).toHaveLength(6);
  // the latest kept, no more
  for (let i = 0; i < SHAPES_KEPT + 4; i++) d.send(String(i));
  expect(t.stats().shapes).toHaveLength(SHAPES_KEPT);
  expect(t.stats().strange).toBe(5 + SHAPES_KEPT + 4);
  t.close();
});

test("the client says what its way counted: the desktop's, through the transport loaded for it", async () => {
  fakeDesktop();
  const core = createCore({ macos: false });
  await tick();
  await tick();
  // the hello posted on its way
  expect(core.transportStats()).toMatchObject({ lost: 0, malformed: 0, posted: 1, posting: null, queued: 0 });
  core.dispose();
});
