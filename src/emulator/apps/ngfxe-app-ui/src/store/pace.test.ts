// SPDX-License-Identifier: MPL-2.0
// The pause and the speed toggled while the core's statuses lag: the store over `@ngfxe/core`'s client, the core a
// script on the other end of its port (each command recorded, each event sent when the test says). A toggle goes by the
// pace the client asked for (`@ngfxe/core`'s `pace.ts`), never by a status sent before the core took the last command,
// so keys typed back to back alternate.

import {
  createCore as createNgCore,
  PROTOCOL,
  WEB_DEFAULT_KEYS,
  type Command,
  type Endpoint,
  type Event,
  type NgfxeCore,
} from "@ngfxe/core";
import { MOCK_FACE, MOCK_KEYS, MockCore } from "@ngfxe/core/mock";
import { afterEach, describe, expect, it } from "vitest";

import { adaptCore } from "../core/wasm";
import { emptyStatus } from "../model/status/status";
import { fakeDeps } from "../test/harness";
import { createAppStore, type AppStore } from "./store";

const made: NgfxeCore[] = [];

afterEach(() => {
  for (const c of made.splice(0)) c.dispose();
});

interface Scripted {
  store: AppStore;
  /** An event of the core's, taken by the page at once. */
  say(event: Event): void;
  /** The core's answer to the page's last `open`: the phone opened. */
  opened(): void;
  /** A status of the running phone's: the machine at `guest_ms`, paused or not, at full speed or not. */
  status(guest_ms: number, paused: boolean, fast?: boolean): void;
  /** The pace's commands the core got so far, in order (`pause`, `resume`, `fast`, `real`), and forgets them. */
  pace(): string[];
}

/** The store over the real client, a phone running: the library is the mock's (one firmware image that runs). */
async function runningPhone(): Promise<Scripted> {
  const sent: Command[] = [];
  // each kind of command's last request id: an answer goes with its request's
  const asked = new Map<string, number>();
  const endpoint: Endpoint = {
    onmessage: null,
    postMessage(message) {
      const m = message as { command: Command; req?: number };
      sent.push(m.command);
      if (m.req !== undefined) asked.set(m.command.type, m.req);
    },
  };
  const answer = (event: Event, req: number | undefined) => {
    endpoint.onmessage?.({
      data: { protocol: PROTOCOL, event, ...(req === undefined ? {} : { req }) },
    } as MessageEvent);
  };
  const say = (event: Event) => {
    answer(event, undefined);
  };
  const opened = () => {
    answer({ type: "opened", face: MOCK_FACE, folder: "phones/a" }, asked.get("open"));
  };
  const ng = createNgCore({ endpoint, store: "memory", links: "ws://none", macos: false });
  const mock = new MockCore({ macos: false });
  made.push(ng, mock);
  say({
    type: "ready",
    protocol: PROTOCOL,
    version: "a script",
    storage: "memory",
    host: "a script",
    capabilities: [],
    unavailable: [],
  });
  say({ type: "keys", ...WEB_DEFAULT_KEYS });
  say({ type: "library", ...(await mock.library()) });
  const store = createAppStore(adaptCore(ng, { kind: "wasm", links: "none" }), fakeDeps());
  await store.getState().start();
  const on = store.getState().powerOn(MOCK_KEYS.phone);
  opened();
  say({ type: "state", state: "running" });
  await on;
  const status = (guest_ms: number, paused: boolean, fast = false) => {
    say({ type: "status", ...emptyStatus(), powered: true, guest_ms, paused, fast });
  };
  status(0, false);
  expect(store.getState().phone).toMatchObject({ state: "running", status: { paused: false, fast: false } });
  return {
    store,
    say,
    opened,
    status,
    pace() {
      const out: string[] = [];
      for (const c of sent.splice(0)) {
        if (c.type !== "phone") continue;
        if (c.cmd === "pause" || c.cmd === "resume") out.push(c.cmd);
        if (c.cmd === "full_speed") out.push(c.on ? "fast" : "real");
      }
      return out;
    },
  };
}

const paused = (s: Scripted) => s.store.getState().phone?.status.paused;

describe("the pace toggled while the core's statuses lag", () => {
  it("pauses, resumes and pauses again though each status is of the pace before", async () => {
    const s = await runningPhone();
    const toggle = () => {
      s.store.getState().runCommand("pause");
    };
    // the machine paused between two taps; the page shows it at once, the core says so a little later
    toggle();
    expect(paused(s)).toBe(true);
    s.status(100, false);
    expect(paused(s)).toBe(true);
    s.status(101, true);
    expect(s.pace()).toEqual(["pause"]);
    // a slice of the tap: resume — a status sent while the machine stood (the key's) comes after it —, 60 ms, pause
    toggle();
    s.status(101, true);
    expect(paused(s)).toBe(false);
    toggle();
    expect(paused(s)).toBe(true);
    // the next slice begins before the core has said anything of the last: resume again
    toggle();
    expect(paused(s)).toBe(false);
    expect(s.pace()).toEqual(["resume", "pause", "resume"]);
    // the core's reports of the three, in the order it took them: the page's last word stands through each
    s.status(160, false);
    expect(paused(s)).toBe(false);
    s.status(161, true);
    expect(paused(s)).toBe(false);
    s.status(161, false);
    expect(s.store.getState()).toMatchObject({ phone: { status: { paused: false } }, pulse: { guest_ms: 161 } });
    // and the slice's end pauses the machine: the driver's wait sees it, and the machine has it
    toggle();
    s.status(221, true);
    expect(s.pace()).toEqual(["pause"]);
    expect(s.store.getState()).toMatchObject({ phone: { status: { paused: true } }, pulse: { guest_ms: 221 } });
  });

  it("toggles full speed likewise", async () => {
    const s = await runningPhone();
    const fast = () => s.store.getState().phone?.status.fast;
    s.store.getState().runCommand("speed");
    s.status(250, false, false);
    expect(fast()).toBe(true);
    s.store.getState().runCommand("speed");
    expect(fast()).toBe(false);
    expect(s.pace()).toEqual(["fast", "real"]);
    s.status(500, false, true);
    expect(fast()).toBe(false);
    s.status(750, false, false);
    expect(fast()).toBe(false);
  });

  it("starts the next phone with nothing asked of it", async () => {
    const s = await runningPhone();
    s.store.getState().runCommand("pause");
    expect(s.pace()).toEqual(["pause"]);
    // restarted before the core said anything of the pause: the new session runs
    const again = s.store.getState().restart("kept");
    s.say({ type: "state", state: "closed" });
    s.opened();
    s.say({ type: "state", state: "running" });
    await again;
    s.status(0, false);
    expect(paused(s)).toBe(false);
    s.store.getState().runCommand("pause");
    expect(s.pace()).toEqual(["pause"]);
  });
});
