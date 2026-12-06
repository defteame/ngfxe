// SPDX-License-Identifier: MPL-2.0
// The app's opt-in counts (`./counts.ts`): nothing while off (the default); while on, one report every five minutes and
// when the page is hidden (at most once a minute), dropped when offline, forgotten when switched off.

import { describe, expect, it } from "vitest";

import contract from "@ngfxe/core/counts.json" with { type: "json" };
import { running, started, wait } from "../test/harness";
import { COUNTS_KEY, HIDDEN_GAP_MS, watchCounts, type CountsDeps } from "./counts";

/** A page's sending, by hand: its clock, its timers fired when the test says, its posts kept. */
interface Page {
  t: number;
  online: boolean;
  posts: { body: unknown; keepalive: boolean }[];
  d: CountsDeps;
  fire: (ms: number) => void;
  hide: () => void;
}

function page(): Page {
  const posts: { body: unknown; keepalive: boolean }[] = [];
  const timers = new Map<number, () => void>();
  const hidden: (() => void)[] = [];
  const d: Page = {
    t: 0,
    online: true,
    posts,
    d: {
      post: async (body: string, keepalive: boolean) => {
        posts.push({ body: JSON.parse(body) as unknown, keepalive });
        await Promise.resolve();
      },
      online: () => d.online,
      now: () => d.t,
      every: (ms: number, f: () => void) => {
        timers.set(ms, f);
        return () => timers.delete(ms);
      },
      onHidden: (f: () => void) => {
        hidden.push(f);
        return () => undefined;
      },
    },
    fire: (ms: number) => {
      timers.get(ms)?.();
    },
    hide: () => {
      for (const f of hidden) f();
    },
  };
  return d;
}

describe("the app's opt-in counts", () => {
  it("count and send nothing while they are off, as they are until turned on", async () => {
    const h = await started();
    expect(h.store.getState().counts).toBe(false);
    const p = page();
    watchCounts(h.store, h.core, p.d);
    await h.store.getState().powerOn();
    await running(h);
    await wait(60);
    for (let i = 0; i < 3; i++) p.fire(1000);
    p.t = 300_000;
    p.fire(contract.rate.refill_s * 1000);
    p.hide();
    expect(p.posts).toEqual([]);
  });

  it("send what happened while on, once each five minutes and when hidden, numbers only", async () => {
    const h = await started();
    h.store.getState().setCounts(true);
    expect(h.deps.stored.get(COUNTS_KEY)).toBe("on");
    const p = page();
    watchCounts(h.store, h.core, p.d);
    await h.store.getState().powerOn();
    await running(h);
    await wait(60);
    for (let i = 0; i < 3; i++) p.fire(1000);
    p.t = 300_000;
    p.fire(contract.rate.refill_s * 1000);
    expect(p.posts).toHaveLength(1);
    const r = p.posts[0];
    expect(r?.keepalive).toBe(false);
    const dsp = h.store.getState().dsp === "lle" ? "lle" : "hle";
    expect(r?.body).toMatchObject({ wire: contract.wire, period_s: 300, phones: { other: 1 }, dsp: { [dsp]: 1 } });
    const speed = (r?.body as { speed: Record<string, number> }).speed;
    expect(Object.values(speed).reduce((a, b) => a + b, 0)).toBe(3);
    // nothing counted since: nothing sent
    p.t = 600_000;
    p.fire(contract.rate.refill_s * 1000);
    expect(p.posts).toHaveLength(1);
    // the page hidden: a keepalive send, at most once a minute
    p.fire(1000);
    p.hide();
    expect(p.posts.at(-1)?.keepalive).toBe(true);
    p.fire(1000);
    p.t += HIDDEN_GAP_MS - 1;
    p.hide();
    expect(p.posts).toHaveLength(2);
  });

  it("drop a report when offline, and forget what was counted when turned off", async () => {
    const h = await started();
    h.store.getState().setCounts(true);
    const p = page();
    watchCounts(h.store, h.core, p.d);
    await h.store.getState().powerOn();
    await running(h);
    await wait(60);
    p.fire(1000);
    p.online = false;
    p.t = 300_000;
    p.fire(contract.rate.refill_s * 1000);
    expect(p.posts).toEqual([]);
    // what was counted offline went with the report: back online, nothing to send
    p.online = true;
    p.t = 600_000;
    p.fire(contract.rate.refill_s * 1000);
    expect(p.posts).toEqual([]);
    p.fire(1000);
    h.store.getState().setCounts(false);
    h.store.getState().setCounts(true);
    p.t = 900_000;
    p.fire(contract.rate.refill_s * 1000);
    expect(p.posts).toEqual([]);
  });
});
