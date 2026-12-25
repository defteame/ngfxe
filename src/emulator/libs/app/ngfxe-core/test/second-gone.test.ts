// SPDX-License-Identifier: MPL-2.0
// A second worker that was gone while a phone ran: the phone stops and says why, and the cores this page makes after
// that have none, for as long as it is open.

import { afterEach, expect, it, vi } from "vitest";

/** The workers the page started. */
const started: Fake[] = [];

class Fake {
  readonly name: string;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  readonly postMessage = vi.fn();
  readonly terminate = vi.fn();
  readonly addEventListener = vi.fn();
  constructor(_: URL, { name }: { name: string }) {
    this.name = name;
    started.push(this);
  }
}

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A page's cores of `family`, each of which stops with a message: whether its worker may start a second one, and what
 *  the page hears. */
async function page(family: string): Promise<(message: string) => { second: boolean; said: string }> {
  vi.stubGlobal("Worker", Fake);
  vi.resetModules();
  const { PROTOCOL, createCore } = await import("../src/index.ts");
  return (message) => {
    const core = createCore({ family, sounds: false });
    let said = "";
    core.on("dead", (e) => (said = e.message));
    const worker = started.at(-1);
    worker?.onmessage?.({ data: { protocol: PROTOCOL, event: { type: "panic", message } } });
    return { second: worker?.name.split(" ").includes("nosecond") === false, said };
  };
}

it.each([
  ["tiku", "the A-DSP's processor core is gone"],
  ["wd2", "the DSP's processor core is gone"],
])("is said, and not started again on this page: %s", async (family, words) => {
  const stopped = await page(family);
  const other = "a fault of another kind";
  const first = stopped(other);
  expect(first.second).toBe(true);
  expect(first.said).toContain(other);
  const gone = stopped(`panicked at line.rs:229: ${words}`);
  expect(gone.second).toBe(true);
  expect(gone.said).toContain(words);
  expect(stopped(other).second).toBe(false);
  expect(stopped(other).second).toBe(false);
});
