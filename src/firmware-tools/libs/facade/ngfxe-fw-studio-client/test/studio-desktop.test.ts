// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
// The firmware studio's client in its desktop program's web view, over Tauri's mocked IPC: the transport speaks the
// studio's protocol, so a message the channel loses on its way is said to the page in the studio's words (an `error`,
// which the page shows), and nothing of another protocol is asked of the studio's core.

import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test } from "vitest";

import { STUDIO_PROTOCOL } from "../src/generated/studio.ts";
import { type Event, createStudio } from "../src/index.ts";
import { CHANNEL_GAP_MS } from "@ngfxe/host-web/tauri";

interface Internals {
  runCallback(id: number, data: unknown): void;
}

/** The mocked IPC: the envelopes the page posted, and a way to answer on its channel. */
function fakeShell() {
  const posted: { protocol: number; command: { type: string } }[] = [];
  let channel: number | null = null;
  mockIPC((cmd, args) => {
    const a = args as { channel?: { id: number }; envelopes?: { protocol: number; command: { type: string } }[] };
    if (cmd === "core_start") {
      channel = a.channel?.id ?? null;
      return null;
    }
    if (cmd === "core_post") {
      posted.push(...(a.envelopes ?? []));
      return null;
    }
    throw new Error(`no such command: ${cmd}`);
  });
  const sendAt = (index: number, message: unknown) => {
    if (channel === null) throw new Error("no channel yet");
    (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__.runCallback(channel, {
      message,
      index,
    });
  };
  return { posted, sendAt };
}

const tick = () => new Promise((ok) => setTimeout(ok, 5));

afterEach(() => {
  clearMocks();
  delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
});

test("a message the channel loses is said in the studio's words, and nothing of another protocol is asked", async () => {
  const shell = fakeShell();
  const studio = createStudio();
  const heard: Event[] = [];
  studio.on((e) => heard.push(e));
  studio.send({ type: "hello", protocol: STUDIO_PROTOCOL });
  await tick();
  await tick();
  const log = (line: string) => ({ protocol: STUDIO_PROTOCOL, event: { type: "log", lines: [line], dropped: 0 } });
  shell.sendAt(0, log("a"));
  // number 1 never comes: lost on its way
  shell.sendAt(2, log("c"));
  await tick();
  await new Promise((ok) => setTimeout(ok, CHANNEL_GAP_MS + 200));
  // each said apart, both kept: what the page heard, and what the studio's core was asked
  expect.soft(heard.map((e) => e.type)).toEqual(["log", "error", "log"]);
  const said = heard[1];
  expect.soft(said?.type === "error" ? said.message : "").toMatch(/^Lost 1 message from/);
  expect.soft(shell.posted.map((e) => [e.protocol, e.command.type])).toEqual([[STUDIO_PROTOCOL, "hello"]]);
  studio.close();
});

test("a preview's bytes come beside their event, as the desktop's core frames them", async () => {
  const shell = fakeShell();
  const studio = createStudio();
  const heard: [Event, Blob | undefined][] = [];
  studio.on((e, bytes) => heard.push([e, bytes]));
  studio.send({ type: "hello", protocol: STUDIO_PROTOCOL });
  await tick();
  await tick();
  // `ngfxe-fw-studio`'s `native::core_thread::beside`: `B`, three zeros, the JSON's length, the JSON, the bytes
  const event = { type: "file_bytes", path: "upp.nor!/@fm/ä.gif", problem: null };
  const json = new TextEncoder().encode(JSON.stringify({ protocol: STUDIO_PROTOCOL, event }));
  const message = new Uint8Array(8 + json.length + 3);
  message[0] = "B".charCodeAt(0);
  new DataView(message.buffer).setUint32(4, json.length, true);
  message.set(json, 8);
  message.set([7, 0, 255], 8 + json.length);
  shell.sendAt(0, message.buffer);
  await tick();
  const [got, bytes] = heard.at(-1) ?? [];
  expect(got).toEqual(event);
  expect([...new Uint8Array((await bytes?.arrayBuffer()) ?? new ArrayBuffer(0))]).toEqual([7, 0, 255]);
  studio.close();
});
