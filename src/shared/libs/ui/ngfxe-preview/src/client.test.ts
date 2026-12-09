// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it, vi } from "vitest";

import type { Decoded } from "../wasm/ngfxe_web_preview.js";
import { workerDecoder, type PreviewWorker } from "./client";
import type { FromWorker, ToWorker } from "./messages";
import { DAMAGED, NO_PREVIEW, TOO_SLOW } from "./pictures";
import { runPreviewWorker, type PreviewGlue, type Scope } from "./run";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const picture: FromWorker = { type: "picture", width: 2, height: 1, loops: 0, cut: false, ground: true, frames: [] };
const tick = () => new Promise((ok) => setTimeout(ok, 0));

/** Workers a test answers for, by their number: each one made, what it was asked, and whether it was ended. */
function workers(answer: (worker: number) => FromWorker | null) {
  const made: { asked: string[]; ended: boolean }[] = [];
  return {
    made,
    worker: (): PreviewWorker => {
      const seen = { asked: [] as string[], ended: false };
      const mine = made.push(seen) - 1;
      const w: PreviewWorker = {
        onmessage: null,
        onerror: null,
        terminate: () => {
          seen.ended = true;
        },
        postMessage: (m: unknown) => {
          const to = m as ToWorker;
          seen.asked.push(to.type === "decode" ? to.kind : to.type);
          if (to.type !== "decode") return;
          const a = answer(mine);
          if (a !== null) queueMicrotask(() => w.onmessage?.({ data: a } as MessageEvent<FromWorker>));
        },
      };
      return w;
    },
    module: () => Promise.resolve(new ArrayBuffer(8)),
  };
}

describe("the preview worker's client", () => {
  it("starts one worker at the first file it is for, handed its module, and keeps it for the next", async () => {
    const h = workers(() => picture);
    const decode = workerDecoder(h);
    expect(decode("jpeg", new Blob())).toBeNull();
    expect(h.made).toHaveLength(0);
    await expect(decode("gif", new Blob())).resolves.toMatchObject({ width: 2, ground: true, photo: false });
    await decode("wbmp", new Blob());
    expect(h.made.map((w) => w.asked)).toEqual([["start", "gif", "wbmp"]]);
  });

  it("ends a worker whose file takes too long, and gives the file after it a new one", async () => {
    const h = workers((n) => (n === 0 ? null : picture));
    const decode = workerDecoder(h, 20);
    const slow = decode("gif", new Blob());
    const after = decode("wbmp", new Blob());
    await expect(slow).rejects.toThrow(TOO_SLOW);
    await expect(after).resolves.toMatchObject({ width: 2 });
    expect(h.made.map((w) => w.ended)).toEqual([true, false]);
  });

  it("says in a sentence why a file is refused, the worker kept", async () => {
    const h = workers(() => ({ type: "refused", why: "damaged" }));
    const decode = workerDecoder(h);
    await expect(decode("wbmp", new Blob())).rejects.toThrow(DAMAGED);
    expect(h.made[0]?.ended).toBe(false);
  });

  it("waits for a module that does not come only so long, and asks for it again at the next file", async () => {
    vi.stubGlobal("createImageBitmap", () => Promise.resolve({ width: 4, height: 3, close: vi.fn() }));
    const h = workers(() => picture);
    let asked = 0;
    const module = () => (++asked === 1 ? new Promise<ArrayBuffer>(() => undefined) : h.module());
    const decode = workerDecoder({ ...h, module }, 20, 20);
    const first = decode("gif", new Blob());
    const next = decode("wbmp", new Blob());
    await expect(first).resolves.toMatchObject({ width: 4, height: 3 });
    await expect(next).resolves.toMatchObject({ width: 2, ground: true });
    expect(h.made.map((w) => w.ended)).toEqual([true, false]);
  });

  it("falls back on the page's own decoder where the worker cannot run", async () => {
    vi.stubGlobal("createImageBitmap", () => Promise.resolve({ width: 4, height: 3, close: vi.fn() }));
    const h = workers(() => picture);
    const decode = workerDecoder({ ...h, module: () => Promise.reject(new Error("HTTP 404")) });
    await expect(decode("gif", new Blob())).resolves.toMatchObject({ width: 4, height: 3 });
    await expect(decode("wbmp", new Blob())).rejects.toThrow(NO_PREVIEW);
  });

  it("ends a worker nothing has asked for a while", async () => {
    vi.useFakeTimers();
    const h = workers(() => picture);
    const shown = workerDecoder(h)("gif", new Blob());
    await vi.advanceTimersByTimeAsync(10);
    await shown;
    expect(h.made[0]?.ended).toBe(false);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(h.made[0]?.ended).toBe(true);
  });
});

describe("the preview worker", () => {
  /** The worker over a module a test makes, and what it answered. */
  function run(decode: PreviewGlue["decode"]) {
    const said: { m: FromWorker; moved: number }[] = [];
    const scope: Scope = {
      onmessage: null,
      postMessage: (m, transfer) => {
        said.push({ m, moved: transfer.length });
      },
    };
    const init = vi.fn(() => Promise.resolve());
    runPreviewWorker({ default: init, decode }, scope);
    const tell = (data: ToWorker) => scope.onmessage?.({ data } as MessageEvent<ToWorker>);
    return { said, init, tell };
  }

  it("starts its module from the bytes it is given, and moves each frame's bitmap to the page", async () => {
    vi.stubGlobal("createImageBitmap", (d: ImageData) => Promise.resolve({ width: d.width }));
    vi.stubGlobal(
      "ImageData",
      class {
        readonly width: number;
        constructor(_data: Uint8ClampedArray, width: number) {
          this.width = width;
        }
      },
    );
    const free = vi.fn();
    const decoded = {
      ...{ width: 2, height: 1, frames: 2, loops: 3, cut: false, ground: false },
      ms: (i: number) => 100 + i,
      pixels: () => new Uint8Array(8),
      free,
    } as unknown as Decoded;
    const w = run(() => decoded);
    const module = new ArrayBuffer(4);
    w.tell({ type: "start", module });
    w.tell({ type: "decode", kind: "gif", bytes: new ArrayBuffer(1) });
    await tick();
    expect(w.init).toHaveBeenCalledWith({ module_or_path: module });
    expect(w.said[0]).toMatchObject({ m: { type: "picture", loops: 3, frames: [{ ms: 100 }, { ms: 101 }] }, moved: 2 });
    expect(free).toHaveBeenCalledOnce();
  });

  it("gives the module's own word for a refusal, and `failed` for anything else", async () => {
    let why = "too-large";
    const w = run(() => {
      throw new Error(why);
    });
    // before its module came
    w.tell({ type: "decode", kind: "gif", bytes: new ArrayBuffer(1) });
    await tick();
    w.tell({ type: "start", module: new ArrayBuffer(4) });
    w.tell({ type: "decode", kind: "gif", bytes: new ArrayBuffer(1) });
    await tick();
    why = "unreachable";
    w.tell({ type: "decode", kind: "gif", bytes: new ArrayBuffer(1) });
    await tick();
    expect(w.said.map((s) => (s.m.type === "refused" ? s.m.why : "picture"))).toEqual([
      "failed",
      "too-large",
      "failed",
    ]);
  });
});
