// SPDX-License-Identifier: MPL-2.0
// The client's sound and the vibra as heard (src/client.ts, src/motor.ts), with a stand-in sink node (no Web Audio
// here): the page's own port goes on the node's port before the core gets that port, so the sink has it before any
// core message; the motor's model goes to the node; each state the sink posts reaches the listeners on the page's
// clock, and the end of carrying once; a replaced sink, or the core's end, releases it. And a page that may share memory
// gives each sink and the core the same memory for the sound.

import { afterEach, describe, expect, it, vi } from "vitest";

import type { MotorModel } from "../src/motor.ts";

/** The node `sinkNode` would make: its port's two ends (the page's, given to the core; the sink's), and what it was
 *  made with. */
interface StandInNode {
  port: MessagePort;
  sinkEnd: MessagePort;
  queueMs: number;
  motor: MotorModel | undefined;
  memory: unknown;
}

const nodes: StandInNode[] = [];

vi.mock("../src/audio.ts", () => ({
  sinkNode: (_context: unknown, _to: unknown, queueMs: number, motor?: MotorModel, ...rest: unknown[]) => {
    const { port1, port2 } = new MessageChannel();
    const node: StandInNode = { port: port1, sinkEnd: port2, queueMs, motor, memory: rest[2] };
    nodes.push(node);
    return Promise.resolve(node);
  },
  setSinkQueue: () => undefined,
}));

const { createCore, PROTOCOL, WEB_DEFAULT_KEYS, DEFAULT_OPTIONS } = await import("../src/index.ts");
const { AHEAD, PAGE_PORT } = await import("../src/motor.ts");
type NgfxeCore = import("../src/index.ts").NgfxeCore;
type VibraAhead = import("../src/index.ts").VibraAhead;
type VibraHeard = import("../src/index.ts").VibraHeard;

const MODEL: MotorModel = { tauUp: 0.032, tauDown: 0.045, opening: 0.004, hold: 0.05, fadeOut: 0.03, peak: 0.05 };

/** A context's clocks as the client reads them: its output timestamp says context time 10 s plays at 5000 ms. */
const CONTEXT = {
  currentTime: 10,
  getOutputTimestamp: () => ({ contextTime: 10, performanceTime: 5000 }),
} as unknown as AudioContext;

interface Got {
  command: { type: string };
  port?: MessagePort;
  memory?: unknown;
}

/** `v`, which a test has made sure of: thrown where it is not there. */
function the<T>(v: T | undefined, what: string): T {
  if (v === undefined) throw new Error(`no ${what}`);
  return v;
}

const open: { core: NgfxeCore; channel: MessageChannel }[] = [];

afterEach(() => {
  vi.unstubAllGlobals();
  for (const { core, channel } of open.splice(0)) {
    core.dispose();
    channel.port2.close();
  }
  for (const n of nodes.splice(0)) n.sinkEnd.close();
});

/** A core started against a scripted one; what it got, by command. */
async function started(): Promise<{ core: NgfxeCore; got: Got[]; next: (type: string) => Promise<Got> }> {
  const channel = new MessageChannel();
  const got: Got[] = [];
  let wake: (() => void) | null = null;
  channel.port2.onmessage = (ev: MessageEvent) => {
    got.push(ev.data as Got);
    wake?.();
  };
  const next = async (type: string): Promise<Got> => {
    for (;;) {
      const i = got.findIndex((g) => g.command.type === type);
      if (i >= 0) return the(got.splice(i, 1)[0], type);
      await new Promise<void>((ok) => (wake = ok));
    }
  };
  const core = createCore({ endpoint: channel.port1, store: "memory", links: "ws://h", macos: false });
  open.push({ core, channel });
  await next("hello");
  const send = (event: unknown) => channel.port2.postMessage({ protocol: PROTOCOL, event });
  send({
    type: "ready",
    protocol: PROTOCOL,
    version: "test",
    storage: "memory",
    host: "a test",
    capabilities: ["page_audio"],
    unavailable: [],
  });
  send({ type: "keys", ...WEB_DEFAULT_KEYS });
  send({
    type: "library",
    panels: [],
    options: [],
    defaults: DEFAULT_OPTIONS,
    sources: "memory",
    busy: false,
    machine_behaviour: 4,
    kept_behaviours: [],
    phones: [],
    images: [],
    used: 0,
  });
  await core.ready();
  await core.library();
  return { core, got, next };
}

/** The messages the sink's end of a node's port gets, as they come. */
function sinkHears(node: StandInNode): {
  said: { data: unknown; ports: readonly MessagePort[] }[];
  until: (n: number) => Promise<void>;
} {
  const said: { data: unknown; ports: readonly MessagePort[] }[] = [];
  let wake: (() => void) | null = null;
  node.sinkEnd.onmessage = (ev: MessageEvent) => {
    said.push({ data: ev.data, ports: ev.ports });
    wake?.();
  };
  return {
    said,
    until: async (n) => {
      while (said.length < n) await new Promise<void>((ok) => (wake = ok));
    },
  };
}

/** What the listeners heard, waited for until there are `n`. */
function listen(core: NgfxeCore): { heard: (VibraHeard | null)[]; until: (n: number) => Promise<void> } {
  const heard: (VibraHeard | null)[] = [];
  let wake: (() => void) | null = null;
  core.onVibraHeard((e) => {
    heard.push(e);
    wake?.();
  });
  return {
    heard,
    until: async (n) => {
      while (heard.length < n) await new Promise<void>((ok) => (wake = ok));
    },
  };
}

describe("the vibra as the sound is heard", () => {
  it("gives the sink the page's port before the core's first message, and the motor's model", async () => {
    const { core, next } = await started();
    await core.attachAudio(CONTEXT, undefined, 1500, MODEL);
    const node = the(nodes[0], "node");
    expect([node.queueMs, node.motor]).toEqual([1500, MODEL]);
    const sink = sinkHears(node);
    // the core, given the node's port, sends the motor's state on it at once
    const audio = await next("audio");
    audio.port?.postMessage("vibra-on");
    await sink.until(2);
    expect(sink.said[0]?.data).toEqual({ type: PAGE_PORT });
    expect(sink.said[0]?.ports).toHaveLength(1);
    expect(sink.said[1]?.data).toBe("vibra-on");
    audio.port?.close();
  });

  it("hears each state on the page's clock, the end of the carrying once, and lets go when the core ends", async () => {
    const { core } = await started();
    const ear = listen(core);
    await core.attachAudio(CONTEXT, undefined, 0, MODEL);
    const node = the(nodes[0], "node");
    const sink = sinkHears(node);
    await sink.until(1);
    const page = the(sink.said[0]?.ports[0], "page port");
    page.postMessage([1, 10.1]);
    page.postMessage([-1, 10.2]);
    page.postMessage([-1, 10.25]);
    page.postMessage([7, 10.3]);
    page.postMessage([0, 10.4]);
    await ear.until(3);
    expect(ear.heard[0]).toEqual({ on: true, at: expect.closeTo(5100, 6) as number });
    expect(ear.heard[1]).toBeNull();
    expect(ear.heard[2]).toEqual({ on: false, at: expect.closeTo(5400, 6) as number });
    core.dispose();
    expect(ear.heard).toHaveLength(4);
    expect(ear.heard[3]).toBeNull();
    page.close();
  });

  it("says the ons on the sound's way: one more from its receipt, one fewer from its sample's output, none at the end", async () => {
    const { core } = await started();
    const got: (VibraAhead | null)[] = [];
    let wake: (() => void) | null = null;
    core.onVibraAhead((e) => {
      got.push(e);
      wake?.();
    });
    await core.attachAudio(CONTEXT, undefined, 1500, MODEL);
    const sink = sinkHears(the(nodes[0], "node"));
    await sink.until(1);
    const page = the(sink.said[0]?.ports[0], "page port");
    const before = performance.now();
    // two sent, queued: each counted from the moment it comes (ahead of its sound), whatever context time it carries
    page.postMessage([AHEAD, 10, 1]);
    page.postMessage([AHEAD, 10.05, 2]);
    // the first heard: one fewer from its sample's output, as the state it brings
    page.postMessage([1, 11.5]);
    page.postMessage([AHEAD, 11.5, 1]);
    // not a count: nothing
    page.postMessage([AHEAD, 11.6, "x"]);
    // the carrying's end: none on the way
    page.postMessage([-1, 12]);
    while (got.length < 4) await new Promise<void>((ok) => (wake = ok));
    const after = performance.now();
    expect(got.map((e) => e?.ons ?? null)).toEqual([1, 2, 1, null]);
    // one more: the page's clock as it came (not its context time's output, 5000 and 5050 ms)
    for (const e of got.slice(0, 2)) {
      expect(the(e ?? undefined, "one more").at).toBeGreaterThanOrEqual(before);
      expect(the(e ?? undefined, "one more").at).toBeLessThanOrEqual(after);
    }
    // one fewer: its sample's output, 11.5 s of the context's at 5000 ms + 1.5 s
    expect(the(got[2] ?? undefined, "one fewer").at).toBeCloseTo(6500, 6);
    page.close();
  });

  it("lets go of a sink replaced: its carrying ended, the new one's heard", async () => {
    const { core } = await started();
    const ear = listen(core);
    await core.attachAudio(CONTEXT, undefined, 0, MODEL);
    const first = sinkHears(the(nodes[0], "node"));
    await first.until(1);
    const page1 = the(first.said[0]?.ports[0], "page port");
    page1.postMessage([1, 10]);
    await ear.until(1);
    await core.attachAudio(CONTEXT, undefined, 0, MODEL);
    expect(ear.heard).toEqual([{ on: true, at: 5000 }, null]);
    const second = sinkHears(the(nodes[1], "second node"));
    await second.until(1);
    const page2 = the(second.said[0]?.ports[0], "page port");
    page2.postMessage([1, 11]);
    await ear.until(3);
    expect(ear.heard[2]).toEqual({ on: true, at: 6000 });
    page1.close();
    page2.close();
  });
});

describe("the sound's memory", () => {
  it("is shared by the sink and the core on a cross-origin isolated page, its own for each sink", async () => {
    vi.stubGlobal("crossOriginIsolated", true);
    const { core, next } = await started();
    const views: Int32Array[] = [];
    for (const i of [0, 1]) {
      const node = await core.attachAudio(CONTEXT);
      expect(node).toBe(nodes[i]);
      const audio = await next("audio");
      const given = nodes[i]?.memory;
      expect(given).toBeInstanceOf(SharedArrayBuffer);
      expect(audio.memory).toBeInstanceOf(SharedArrayBuffer);
      const here = new Int32Array(given as SharedArrayBuffer);
      here[0] = 7 + i;
      expect(new Int32Array(audio.memory as SharedArrayBuffer)[0]).toBe(7 + i);
      views.push(here);
      audio.port?.close();
    }
    expect(views[0]?.[0]).toBe(7);
  });

  it("is none elsewhere", async () => {
    const { core, next } = await started();
    await core.attachAudio(CONTEXT);
    const audio = await next("audio");
    expect(nodes[0]?.memory).toBeUndefined();
    expect("memory" in audio).toBe(false);
    audio.port?.close();
  });
});
