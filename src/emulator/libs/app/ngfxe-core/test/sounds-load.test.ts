// SPDX-License-Identifier: MPL-2.0
// A built-in sound's file as the browser's worker asks for it (../src/sounds/load.ts): an answer that stops coming (the
// connection still open, as a browser that never hands the body's last part to the reader leaves it) is aborted and
// asked once more; a second stall fails. A module's .wasm is asked for the same way (../src/worker/stall.ts). The scope's own `fetch` stands in for the test's too, so a worker that asked
// without the stall's guard would wait for good.

import { afterEach, describe, expect, it, vi } from "vitest";

import { browserSoundFiles } from "../src/sounds/load.ts";
import { fetchModule } from "../src/worker/stall.ts";

const BASE = "https://sounds.example/sounds/";
const FILE = new Uint8Array(Array.from({ length: 4096 }, (_, i) => i & 0xff));

/** A server whose first `stalls` answers send the file's first half, then nothing and no end (an abort ends them); its
 *  next answers the whole file. */
function stalling(stalls: number, file = FILE): { fetch: typeof fetch; asked: string[] } {
  const asked: string[] = [];
  let left = stalls;
  const f = (input: RequestInfo | URL, init?: RequestInit) => {
    asked.push(typeof input === "string" ? input : input instanceof URL ? input.href : input.url);
    const stall = left > 0;
    left -= 1;
    let sent = false;
    const body = new ReadableStream<Uint8Array>({
      pull(c): Promise<void> | undefined {
        if (!sent) {
          sent = true;
          c.enqueue(stall ? file.slice(0, file.length / 2) : file.slice());
          return undefined;
        }
        if (!stall) {
          c.close();
          return undefined;
        }
        // nothing more, and no end: only an abort ends the answer
        return new Promise<void>(() => {
          init?.signal?.addEventListener("abort", () => c.error(new DOMException("aborted", "AbortError")), {
            once: true,
          });
        });
      },
    });
    return Promise.resolve(new Response(body, { status: 200 }));
  };
  return { fetch: f, asked };
}

describe("a module's .wasm", () => {
  it("is asked again when its answer stalls, and fails when it does twice", async () => {
    // the empty module: its magic and version
    const wasm = new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);
    const url = new URL("https://app.example/assets/pc_bg.wasm");
    const s = stalling(1, wasm);
    expect(await fetchModule(url, s.fetch, 50)).toBeInstanceOf(WebAssembly.Module);
    expect(s.asked).toHaveLength(2);
    await expect(fetchModule(url, stalling(2, wasm).fetch, 50)).rejects.toThrow(/nothing came for 50 ms, twice/);
  });
});

describe("a built-in sound's file", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("is asked again when its answer stalls", async () => {
    const s = stalling(1);
    vi.stubGlobal("fetch", s.fetch);
    const got = await browserSoundFiles(BASE, s.fetch, 100).fetch("radio/a.opus");
    expect(got).toEqual(FILE);
    expect(s.asked).toEqual([`${BASE}radio/a.opus`, `${BASE}radio/a.opus`]);
  });

  it("fails, said so, when its answer stalls twice", async () => {
    const s = stalling(2);
    vi.stubGlobal("fetch", s.fetch);
    await expect(browserSoundFiles(BASE, s.fetch, 100).fetch("radio/a.opus")).rejects.toThrow(
      /radio\/a\.opus: nothing came for 100 ms, twice: the server or the network stalls/,
    );
    expect(s.asked.length).toBe(2);
  });

  it("is not kept half when the storage refuses it, its writable let go", async () => {
    const done: string[] = [];
    const writable = {
      write: () => Promise.reject(new DOMException("full", "QuotaExceededError")),
      close: () => {
        done.push("close");
        return Promise.resolve();
      },
      abort: () => {
        done.push("abort");
        return Promise.resolve();
      },
    };
    const dir = {
      getFileHandle: () => Promise.resolve({ createWritable: () => Promise.resolve(writable) }),
    };
    vi.stubGlobal("navigator", {
      storage: { getDirectory: () => Promise.resolve({ getDirectoryHandle: () => Promise.resolve(dir) }) },
    });
    await expect(browserSoundFiles(BASE).keep("ab", FILE)).rejects.toThrow("full");
    expect(done).toEqual(["abort"]);
  });
});
