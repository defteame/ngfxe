// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it, vi } from "vitest";

import { decode, fit, inTime, PictureProblem, TOO_LARGE, TOO_SLOW, DAMAGED, NO_PREVIEW } from "./pictures";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("a picture's size in its box", () => {
  it("is whole steps of the screen's pixels where it fits", () => {
    expect(fit({ width: 128, height: 96 }, { width: 400, height: 300 }, 1)).toEqual({
      width: 384,
      height: 288,
      crisp: true,
    });
    // a screen of two to one has finer steps
    expect(fit({ width: 128, height: 96 }, { width: 350, height: 300 }, 2)).toEqual({
      width: 320,
      height: 240,
      crisp: true,
    });
  });

  it("is never more than eight times its own", () => {
    expect(fit({ width: 10, height: 10 }, { width: 400, height: 300 }, 1).width).toBe(80);
  });

  it("fills its box where it is a photo, smooth up to twice its size and in whole steps past it", () => {
    const photo = { width: 352, height: 288, photo: true };
    expect(fit(photo, { width: 528, height: 432 }, 1)).toEqual({ width: 528, height: 432, crisp: false });
    expect(fit({ ...photo, width: 128, height: 96 }, { width: 528, height: 400 }, 1)).toEqual({
      width: 512,
      height: 384,
      crisp: true,
    });
  });

  it("shrinks where it does not fit", () => {
    expect(fit({ width: 640, height: 480 }, { width: 320, height: 300 }, 1)).toEqual({
      width: 320,
      height: 240,
      crisp: false,
    });
  });
});

describe("the page's decoder", () => {
  it("refuses in sentences: damaged, too large, not a kind it knows", async () => {
    vi.stubGlobal("createImageBitmap", () => Promise.reject(new Error("the source image could not be decoded")));
    await expect(decode("jpeg", new Blob())).rejects.toThrow(DAMAGED);
    const close = vi.fn();
    vi.stubGlobal("createImageBitmap", () => Promise.resolve({ width: 60_000, height: 60_000, close }));
    await expect(decode("jpeg", new Blob())).rejects.toThrow(TOO_LARGE);
    expect(close).toHaveBeenCalledOnce();
    await expect(decode("wbmp", new Blob())).rejects.toThrow(NO_PREVIEW);
  });

  it("hands the bytes over as the kind they are, whatever the file was called", async () => {
    const seen: string[] = [];
    vi.stubGlobal("createImageBitmap", (b: Blob) => {
      seen.push(b.type);
      return Promise.resolve({ width: 2, height: 2, close: vi.fn() });
    });
    await decode("jpeg", new Blob([], { type: "text/html" }));
    expect(seen).toEqual(["image/jpeg"]);
  });

  it("gives up on a picture that takes too long, and lets go what comes after", async () => {
    vi.useFakeTimers();
    let come: (v: string) => void = () => undefined;
    const late = vi.fn();
    const waits = inTime(
      new Promise<string>((ok) => {
        come = ok;
      }),
      late,
      1000,
    );
    const said = expect(waits).rejects.toThrow(new PictureProblem(TOO_SLOW));
    await vi.advanceTimersByTimeAsync(1000);
    await said;
    come("after all");
    await vi.advanceTimersByTimeAsync(0);
    expect(late).toHaveBeenCalledWith("after all");
  });

  it("gives way to the host's for the kinds it knows", async () => {
    const picture = { width: 1, height: 1, frames: [], loops: 0, photo: false, ground: true, cut: false };
    const host = vi.fn((kind: string) => (kind === "wbmp" ? Promise.resolve(picture) : null));
    await expect(decode("wbmp", new Blob(), host)).resolves.toBe(picture);
  });
});
