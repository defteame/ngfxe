// SPDX-License-Identifier: MPL-2.0
// What outlives a phone's end: a reset's restart, and a change that waits for one.
// @vitest-environment happy-dom
import { act, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { createMockCore } from "../core/mock";
import type { Core, PhoneState } from "../core/types";
import { running, runningStore } from "../test/harness";
import { RESET_ALONE, RESET_BY_TOOL } from "./store";

/** A demo core whose phone state a test can tell the page. */
function telling(): { core: Core; state: (s: PhoneState) => void } {
  const core = createMockCore({ tickMs: 20 });
  const heard: ((s: PhoneState) => void)[] = [];
  const on = core.on.bind(core);
  core.on = (name: string, f: (x: never) => void) => {
    if (name === "state") heard.push(f as unknown as (s: PhoneState) => void);
    return on(name as never, f as never);
  };
  return {
    core,
    state: (s) => {
      for (const f of heard) f(s);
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
