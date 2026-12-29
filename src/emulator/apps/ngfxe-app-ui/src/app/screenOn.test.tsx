// SPDX-License-Identifier: MPL-2.0
// The device's screen in the Android app: the page's words to the shell as a phone starts and is paused.

import { act } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../test/app";

let said: string[] = [];

beforeEach(() => {
  said = [];
  vi.stubGlobal("ngfxeShell", {
    postMessage: (word: string) => {
      if (word.startsWith("!screen")) said.push(word);
    },
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the device's screen", () => {
  it("stays on while a phone runs, and not while it is paused", async () => {
    const h = await runningPhone("dies/ab12-0100/r3/final.nor");
    expect(said.at(-1)).toBe("!screen on");
    const pause = (paused: boolean) => {
      act(() => {
        h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status: { ...s.phone.status, paused } } }));
      });
    };
    pause(true);
    expect(said.at(-1)).toBe("!screen off");
    pause(false);
    expect(said.at(-1)).toBe("!screen on");
  });
});
