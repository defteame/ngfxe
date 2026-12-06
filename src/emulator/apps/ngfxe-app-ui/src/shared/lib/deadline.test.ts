// SPDX-License-Identifier: MPL-2.0
// A promise given a time limit: its value in time, else the fallback or a rejection naming what was waited for.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { deadline, within } from "./deadline";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

/** A promise settled by hand. */
function later<T>() {
  let ok: (v: T) => void = () => undefined;
  let fail: (e: unknown) => void = () => undefined;
  const p = new Promise<T>((a, b) => {
    ok = a;
    fail = b;
  });
  return { p, ok, fail };
}

describe("within", () => {
  it("gives the value that comes in time", async () => {
    const w = later<number>();
    const out = within(w.p, 1000, -1);
    w.ok(7);
    await expect(out).resolves.toBe(7);
  });

  it("gives the fallback once the time is up, or where the promise fails", async () => {
    const slow = within(later<number>().p, 1000, -1);
    await vi.advanceTimersByTimeAsync(1000);
    await expect(slow).resolves.toBe(-1);
    const w = later<number>();
    const failed = within(w.p, 1000, -1);
    w.fail(new Error("no"));
    await expect(failed).resolves.toBe(-1);
  });
});

describe("deadline", () => {
  it("gives the value that comes in time", async () => {
    const w = later<string>();
    const out = deadline(w.p, 1000, "the picture");
    w.ok("ok");
    await expect(out).resolves.toBe("ok");
  });

  it("rejects once the time is up, naming what was waited for", async () => {
    const out = deadline(later<string>().p, 15_000, "the picture");
    const seen = expect(out).rejects.toThrow("the picture: no answer within 15 s");
    await vi.advanceTimersByTimeAsync(15_000);
    await seen;
  });

  it("passes a failure on, as an Error", async () => {
    const w = later<string>();
    const out = deadline(w.p, 1000, "x");
    w.fail("plain words");
    await expect(out).rejects.toThrow(new Error("plain words"));
  });
});
