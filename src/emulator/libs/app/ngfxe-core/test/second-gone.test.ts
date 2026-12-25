// SPDX-License-Identifier: MPL-2.0
// A second worker that was gone while a phone ran: the phone stops and says why, and the cores this page makes after
// that have none, for as long as it is open.

import { afterEach, expect, it, vi } from "vitest";

import { PROTOCOL, SECOND_GONE, createCore } from "../src/index.ts";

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

/** A core of the 6230's family that stops with `message`: whether its worker may start a second one, and what the page
 *  hears. */
function stopped(message: string): { second: boolean; said: string } {
  const core = createCore({ family: "tiku", sounds: false });
  let said = "";
  core.on("dead", (e) => (said = e.message));
  const worker = started.at(-1);
  worker?.onmessage?.({ data: { protocol: PROTOCOL, event: { type: "panic", message } } });
  return { second: worker?.name.split(" ").includes("nosecond") === false, said };
}

it("is said, and not started again on this page", () => {
  vi.stubGlobal("Worker", Fake);
  const other = "a fault of another kind";
  const first = stopped(other);
  expect(first.second).toBe(true);
  expect(first.said).toContain(other);
  const gone = stopped(`panicked at line.rs:229: ${SECOND_GONE}`);
  expect(gone.second).toBe(true);
  expect(gone.said).toContain(SECOND_GONE);
  expect(stopped(other).second).toBe(false);
  expect(stopped(other).second).toBe(false);
});
