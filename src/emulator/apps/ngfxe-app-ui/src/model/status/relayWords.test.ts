// SPDX-License-Identifier: MPL-2.0
// The relay's states in the page's words (`./relayWords.ts`): nothing while it works, each state while it lasts, a
// toast on entering one at most every 30 s, *back* only after a state a toast showed.

import { describe, expect, it } from "vitest";

import type { RelayHealth } from "../../core/types";
import { CODE_CHANGED } from "../../core/gate";
import {
  BACK,
  RELOAD_WORDS,
  TOAST_GAP_MS,
  type ToastMemory,
  relayBanner,
  relayItem,
  relayStatus,
  relayToast,
  relayToastFor,
} from "./relayWords";

const working: RelayHealth = { state: "working" };
const busy: RelayHealth = { state: "busy", seconds: 12 };
const down: RelayHealth = { state: "unavailable", seconds: 20 };
const fresh: ToastMemory = { at: -Infinity, shown: false };

describe("the relay's states in words", () => {
  it("says nothing while the relay works", () => {
    expect(relayItem(working)).toBeNull();
    expect(relayToast(working)).toBeNull();
    expect(relayBanner(working)).toBeNull();
    expect(relayStatus(working)).toBeNull();
  });

  it("says each state while it lasts, in its tone", () => {
    expect(relayItem(busy)).toMatchObject({ text: "Gateway busy, retrying in 12 s", tone: "warn" });
    expect(relayToast(busy)).toBe("Gateway busy, trying again in 12 s");
    expect(relayItem({ state: "used_up" })).toMatchObject({
      text: "Gateway limit reached until 00:00 UTC",
      tone: "warn",
    });
    expect(relayItem(down)).toMatchObject({ text: "No gateway", tone: "dim" });
    expect(relayItem({ state: "unavailable", seconds: 0 })?.text).toBe("No gateway");
    expect(relayItem({ state: "offline" })).toMatchObject({ text: "Offline", tone: "dim" });
    expect(relayItem({ state: "code_changed" })).toMatchObject({ text: "Access code changed", tone: "error" });
    expect(relayItem({ state: "reload" })).toMatchObject({ text: "Reload needed", tone: "error" });
    expect(relayStatus(down)).toBe("No gateway");
  });

  it("raises a banner, not a toast, for a changed code and an old page", () => {
    expect(relayBanner({ state: "code_changed" })).toBe(`${CODE_CHANGED}.`);
    expect(relayBanner({ state: "reload" })).toBe(RELOAD_WORDS);
    expect(relayToast({ state: "code_changed" })).toBeNull();
    expect(relayToast({ state: "reload" })).toBeNull();
  });
});

describe("the relay's toasts", () => {
  it("toasts a state entered while a phone uses the relay, and back once it works again", () => {
    const a = relayToastFor(working, busy, true, 1_000, fresh);
    expect(a.toast).toEqual({ text: relayToast(busy), back: false });
    // the seconds counting down are the same state: no second toast
    expect(relayToastFor(busy, { state: "busy", seconds: 11 }, true, 2_000, a.memory).toast).toBeNull();
    const b = relayToastFor(busy, working, true, 13_000, a.memory);
    expect(b.toast).toEqual({ text: BACK, back: true });
    expect(b.memory.shown).toBe(false);
  });

  it("toasts at most once in 30 s", () => {
    const a = relayToastFor(working, busy, true, 0, fresh);
    const b = relayToastFor(busy, down, true, TOAST_GAP_MS - 1, a.memory);
    expect(b.toast).toBeNull();
    expect(relayToastFor(down, { state: "offline" }, true, TOAST_GAP_MS, b.memory).toast?.text).toBe(
      relayToast({ state: "offline" }),
    );
  });

  it("says nothing while no phone uses the relay, and no back for a state never shown", () => {
    const a = relayToastFor(working, down, false, 0, fresh);
    expect(a.toast).toBeNull();
    expect(relayToastFor(down, working, true, 5_000, a.memory).toast).toBeNull();
  });
});
