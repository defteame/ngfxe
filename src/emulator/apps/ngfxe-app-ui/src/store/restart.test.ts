// SPDX-License-Identifier: MPL-2.0
// What outlives a phone's end: a reset's restart, and a change that waits for one.
// @vitest-environment happy-dom
import { act, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { SECOND_GONE } from "@ngfxe/core";

import { createMockCore } from "../core/mock";
import type { Core, PhoneState } from "../core/types";
import { running, runningStore } from "../test/harness";
import { CAME_BACK_SHORT } from "../model/status/status";
import type { PhoneSession } from "./state";
import { RESET_ALONE, RESET_BY_TOOL } from "./store";

/** A demo core whose phone state, and whose end, a test can tell the page. */
function telling(): { core: Core; state: (s: PhoneState) => void; dead: (why: string) => void } {
  const core = createMockCore({ tickMs: 20 });
  const heard: ((s: PhoneState) => void)[] = [];
  const ends: ((why: string) => void)[] = [];
  const on = core.on.bind(core);
  core.on = (name: string, f: (x: never) => void) => {
    if (name === "state") heard.push(f as unknown as (s: PhoneState) => void);
    if (name === "dead") ends.push(f as unknown as (why: string) => void);
    return on(name as never, f as never);
  };
  return {
    core,
    state: (s) => {
      for (const f of heard) f(s);
    },
    dead: (why) => {
      for (const f of ends) f(why);
    },
  };
}

describe("a phone the firmware reset by itself", () => {
  it.each([
    [true, RESET_BY_TOOL],
    [false, RESET_ALONE],
  ])("starts again with its options and says why (a PC tool: %s)", async (tool, words) => {
    const t = telling();
    const h = await runningStore(undefined, { core: t.core });
    act(() => {
      h.store.getState().changeRunning({ fbus_tcp: "6000", network_name: "Waits" });
    });
    const before = h.store.getState().phone?.session;
    act(() => {
      t.state({ reset: { tool } });
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.session).not.toBe(before);
      expect(h.store.getState().phone?.state).toBe("running");
      expect(h.store.getState().notice?.text).toBe(words);
    });
    const { options } = h.store.getState().phone ?? {};
    expect(options?.fbus_tcp).toBe("6000");
    // what waited for a restart has had it
    expect(options?.network_name).toBe("Waits");
    expect(h.store.getState().pending.options).toEqual({});
    expect(h.store.getState().dialog).toBeNull();
  });
});

describe("a phone whose second worker is gone", () => {
  const gone = `the core panicked: panicked at line.rs:409: the ${SECOND_GONE}`;

  it("is started again from its memory, says so, and once alone", async () => {
    const t = telling();
    const opened: Parameters<Core["open"]>[] = [];
    const open = t.core.open.bind(t.core);
    t.core.open = (...args: Parameters<Core["open"]>) => {
      opened.push(args);
      return open(...args);
    };
    const h = await runningStore(undefined, { core: t.core });
    const before = h.store.getState().phone;
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && { ...s.phone, status: { ...s.phone.status, pose: 1, telephone: false } },
      }));
    });
    act(() => {
      t.dead(gone);
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.session).not.toBe(before?.session);
      expect(h.store.getState().phone?.state).toBe("running");
      expect(h.store.getState().notice).toMatchObject({ text: CAME_BACK_SHORT, error: false });
    });
    expect(h.store.getState().phone?.key).toBe(before?.key);
    expect(h.store.getState().phone?.options).toEqual(before?.options);
    expect(h.store.getState().dialog).toBeNull();
    // the phone's own memory as its folder has it, never a new one or a snapshot; its lid and its telephone as they were
    expect(opened).toHaveLength(2);
    expect(opened.at(-1)?.[0]).toBe(before?.key);
    expect(opened.at(-1)?.[2]).toBe("kept");
    expect(opened.at(-1)?.[4]).toEqual({ pose: 1, telephone: false });
    // the core in its place has no second worker: one that ends so all the same is told, not started over and over
    const { session } = h.store.getState().phone ?? {};
    act(() => {
      t.dead(gone);
    });
    expect(h.store.getState().phone?.state).toEqual({ panicked: gone });
    expect(h.store.getState().phone?.session).toBe(session);
    expect(opened).toHaveLength(2);
  });

  it.each<[string, string, (p: PhoneSession) => Partial<PhoneSession>]>([
    ["its core ended for another reason", "the core panicked: another fault", () => ({})],
    ["it still starts", gone, () => ({ state: "opening" })],
    ["it keeps no memory", gone, (p) => ({ options: { ...p.options, keep_state: false } })],
    ["its memory was not kept last", gone, (p) => ({ status: { ...p.status, not_kept: "the disk is full" } })],
  ])("is left where it is, and that said, where %s", async (_, why, change) => {
    const t = telling();
    const h = await runningStore(undefined, { core: t.core });
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, ...change(s.phone) } }));
    });
    const { session } = h.store.getState().phone ?? {};
    act(() => {
      t.dead(why);
    });
    expect(h.store.getState().phone?.state).toEqual({ panicked: why });
    expect(h.store.getState().phone?.session).toBe(session);
    expect(h.store.getState().notice).toBeNull();
  });

  it("is not started again where its person was stopping it", async () => {
    const t = telling();
    const h = await runningStore(undefined, { core: t.core });
    const { session } = h.store.getState().phone ?? {};
    act(() => {
      h.store.setState({ closing: true });
      t.dead(gone);
    });
    expect(h.store.getState().closing).toBe(false);
    expect(h.store.getState().phone?.state).toEqual({ panicked: gone });
    expect(h.store.getState().phone?.session).toBe(session);
  });
});

describe("a change that waits for a restart", () => {
  it("is kept when the phone is stopped, and the next start has it", async () => {
    const h = await runningStore();
    const key = h.store.getState().phone?.key ?? "";
    act(() => {
      h.store.getState().changeRunning({ network_name: "Waits" });
    });
    expect(h.store.getState().phone?.options.network_name).not.toBe("Waits");
    act(() => {
      h.store.getState().stop(true);
    });
    expect(h.store.getState().pending.options).toEqual({});
    await act(async () => {
      await h.store.getState().powerOn(key);
    });
    await running(h);
    expect(h.store.getState().phone?.options.network_name).toBe("Waits");
  });
});
