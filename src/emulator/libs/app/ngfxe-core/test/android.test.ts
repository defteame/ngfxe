// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
// The emulator's transport in the Android app (../src/android-transport.ts over `@ngfxe/host-web`'s `android`), over a
// port of the test's own in the shell's place: `createCore` takes it where the shell runs a native core; nothing goes
// out before that core runs; the envelopes go in order, one message each; events come as text or as bytes, pictures and
// files as bytes; each picture drawn frees the way for the next.

import type { AndroidPort } from "@ngfxe/host-web/android";
import { afterEach, expect, test } from "vitest";

import { androidTransport } from "../src/android-transport.ts";
import { PROTOCOL } from "../src/generated/protocol.ts";
import { createCore, inDesktop, nativeCore, WEB_DEFAULT_KEYS } from "../src/index.ts";

/** The shell's side of the port: what the page sent, and a way to answer. */
class Shell implements AndroidPort {
  sent: string[] = [];
  onmessage: ((ev: MessageEvent) => void) | null = null;
  postMessage(m: string): void {
    this.sent.push(m);
  }
  say(data: unknown): void {
    this.onmessage?.({ data } as MessageEvent);
  }
  event(event: object): void {
    this.say(JSON.stringify({ protocol: PROTOCOL, event }));
  }
  /** The commands sent, by their types. */
  commands(): string[] {
    return this.sent
      .filter((m) => m.startsWith("{"))
      .map((m) => (JSON.parse(m) as { command: { type: string } }).command.type);
  }
  /** The shell's own words sent. */
  words(): string[] {
    return this.sent.filter((m) => m.startsWith("!"));
  }
}

const page = globalThis as Record<string, unknown>;
const tick = () => new Promise((ok) => setTimeout(ok, 5));

/** The app's page over its native core: its shell's two ports. */
function app(): Shell {
  const shell = new Shell();
  page.ngfxeShell = {};
  page.ngfxeCore = shell;
  return shell;
}

afterEach(() => {
  delete page.ngfxeShell;
  delete page.ngfxeCore;
});

function picture(whole: 0 | 1, w: number, h: number): ArrayBuffer {
  const frame = new Uint8Array(8 + w * h * 4);
  frame.set([0x46, whole, w, 0, h, 0, 0, 0]);
  return frame.buffer;
}

const command = (type: string) => ({ protocol: PROTOCOL, command: { type } });

test("in the Android app the core is the app's own, spoken to as the worker is", async () => {
  const shell = app();
  expect([nativeCore(), inDesktop()]).toEqual([true, false]);
  const core = createCore({ macos: false });
  await tick();
  await tick();
  // nothing but the start before the core runs
  expect(shell.sent).toEqual(["!start"]);
  shell.say("!started");
  expect(shell.commands()[0]).toBe("hello");
  shell.event({
    type: "ready",
    protocol: PROTOCOL,
    version: "t",
    storage: "the app's folder",
    host: "the Android app",
    capabilities: ["host_audio"],
    unavailable: [],
  });
  shell.event({ type: "keys", ...WEB_DEFAULT_KEYS });
  expect((await core.ready()).capabilities).toEqual(["host_audio"]);
  core.dispose();
});

test("the envelopes go in the order given, those from before the core runs first, each once", () => {
  const shell = new Shell();
  const t = androidTransport(shell);
  t.postMessage(command("a"));
  t.postMessage({ ...command("b"), req: 7 });
  expect([shell.commands(), t.stats().queued]).toEqual([[], 2]);
  shell.say("!started");
  t.postMessage(command("c"));
  expect(shell.commands()).toEqual(["a", "b", "c"]);
  expect(JSON.parse(shell.sent[2] ?? "")).toEqual({ ...command("b"), req: 7 });
  expect(t.stats()).toMatchObject({ posted: 3, queued: 0, lost: 0, malformed: 0 });
});

test("a core that does not start ends the client with the shell's reason", () => {
  const shell = new Shell();
  const t = androidTransport(shell);
  const got: unknown[] = [];
  t.onmessage = (ev) => got.push(ev.data);
  shell.say("!refused the built-in sounds are not here");
  const message = "the app's core did not start: the built-in sounds are not here";
  expect(got).toEqual([{ protocol: PROTOCOL, event: { type: "panic", message } }]);
  t.postMessage(command("a"));
  expect(shell.sent).toEqual(["!start"]);
});

test("a picture is drawn at the display's scale and frees the way, and one drawn whole goes as it is", () => {
  const shell = new Shell();
  const t = androidTransport(shell);
  shell.say("!started");
  const canvas = { width: 0, height: 0, getContext: () => null };
  t.postMessage({ protocol: PROTOCOL, command: { type: "display", scale: 3 }, canvas });
  shell.say(picture(0, 3, 2));
  expect([canvas.width, canvas.height]).toEqual([9, 6]);
  expect(shell.words()).toEqual(["!start", "!painted"]);
  shell.say(picture(1, 12, 8));
  expect([canvas.width, canvas.height]).toEqual([12, 8]);
  // bytes that are no picture are counted, and hold nothing up either
  shell.say(new Uint8Array([0x46, 0, 9, 0, 9, 0, 0, 0]).buffer);
  expect([canvas.width, canvas.height]).toEqual([12, 8]);
  expect(shell.words()).toEqual(["!start", "!painted", "!painted", "!painted"]);
  expect(t.stats().malformed).toBe(1);
});

test("an event comes as text, a long one as its bytes, and one with a file has it beside", async () => {
  const shell = new Shell();
  const t = androidTransport(shell);
  const got: { event: { type: string; text?: string }; blob?: Blob }[] = [];
  t.onmessage = (ev) => got.push(ev.data as (typeof got)[number]);
  const text = JSON.stringify({ protocol: PROTOCOL, event: { type: "notice", text: "Zażółć" } });
  shell.say(text);
  shell.say(new TextEncoder().encode(text).buffer);
  expect(got).toEqual([JSON.parse(text), JSON.parse(text)]);
  expect(got[1]?.blob).toBeUndefined();

  const json = new TextEncoder().encode(JSON.stringify({ protocol: PROTOCOL, event: { type: "skin_file" } }));
  const m = new Uint8Array(8 + json.length + 4);
  m.set([0x42, 0, 0, 0, json.length, 0, 0, 0]);
  m.set(json, 8);
  m.set([0x89, 0x50, 0x4e, 0x47], 8 + json.length);
  shell.say(m.buffer);
  expect(got[2]?.event.type).toBe("skin_file");
  expect(new Uint8Array((await got[2]?.blob?.arrayBuffer()) ?? [])).toEqual(new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
  // no picture among them: the way for pictures was never taken
  expect(shell.words()).toEqual(["!start"]);
});

test("what does not read is counted and holds nothing back; a closed page's port is let go", () => {
  const shell = new Shell();
  const t = androidTransport(shell);
  const got: unknown[] = [];
  t.onmessage = (ev) => got.push(ev.data);
  shell.say("!started");
  shell.say("{ no json");
  shell.say("!nothing we know");
  shell.say(new Uint8Array([0x42, 0, 0, 0, 99, 0, 0, 0]).buffer);
  shell.say(5);
  expect([t.stats().malformed, got]).toEqual([4, []]);
  t.close();
  expect(shell.onmessage).toBeNull();
  t.postMessage(command("late"));
  expect(shell.commands()).toEqual([]);
});
