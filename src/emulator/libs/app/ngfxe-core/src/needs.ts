// SPDX-License-Identifier: MPL-2.0
// What a browser must have for the web core, in one table: each feature the client needs with no way round it, how it
// is detected, when it is needed (to start the core, `start`, or to show a running phone, `phone`) and the first
// versions that have it. A page checks before it starts the core and before it starts a phone, and names what is
// missing and where it came in, rather than trying what would throw and leave the page blank. The desktop app's core
// runs natively and needs none of these.
//
// In the table:
// - **module workers** (`new Worker(url, { type: "module" })`): the core's worker, the LLE's and the factory's are ES
//   modules;
// - **WebAssembly with the features the core's modules are built with** (`cargo xtask web`'s list: bulk memory,
//   multi-value, mutable globals, non-trapping float-to-int, reference types, sign extension): one small module that
//   uses each, validated;
// - **OffscreenCanvas**, a canvas handed to a worker (`transferControlToOffscreen`) and drawn there in 2D: the screen.
//
// Not in it, each with a way round: the page's sound (an AudioWorklet; without it a phone is silent, with a notice),
// shared memory between workers (cross-origin isolation; LLE's blocks come back as messages instead), the private file
// system (IndexedDB instead), Web Locks (no other tab is asked), gzip streams and `crypto.subtle` (an image's download
// reports it cannot be checked), the camera's track processor (a video element instead).
//
// Every row's versions (`since`) [W]: MDN browser-compat-data, read 2026-11-12, each feature's `version_added` for
// Chrome, Firefox and Safari (Edge mirrors Chrome from 79; Safari on iOS mirrors Safari).

/** What a page knows of its browser: the window's globals (a test gives its own). */
export interface BrowserScope {
  Worker?: unknown;
  WebAssembly?: { validate?: (bytes: Uint8Array) => boolean };
  OffscreenCanvas?: unknown;
  HTMLCanvasElement?: { prototype?: { transferControlToOffscreen?: unknown } };
}

/** When a feature is wanted: to start the core, or to show a running phone. */
export type NeedAt = "start" | "phone";

/** A feature the web core cannot do without. */
export interface Need {
  /** Its name in the table. */
  id: "module_workers" | "wasm" | "offscreen_canvas";
  /** When it is wanted. */
  at: NeedAt;
  /** What it is, in plain words. */
  words: string;
  /** The first versions that have it, in plain words [W] (module head: the source and the date read). */
  since: string;
  /** Whether `scope` has it. */
  has(scope: BrowserScope): boolean;
}

/** A module that uses each WebAssembly feature the core's modules are built with: a function of
 *  `(f32, externref) -> (i32, i32, externref)` (multi-value; an `externref`: reference types) whose body fills memory
 *  (`memory.fill`: bulk memory), sign-extends a byte (`i32.extend8_s`) and truncates a float without trapping
 *  (`i32.trunc_sat_f32_s`), beside an exported mutable global (mutable globals). A browser without one of them does
 *  not validate it [D]. */
export const WASM_PROBE = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  // the type: (f32, externref) -> (i32, i32, externref)
  0x01, 0x09, 0x01, 0x60, 0x02, 0x7d, 0x6f, 0x03, 0x7f, 0x7f, 0x6f,
  // one function of it
  0x03, 0x02, 0x01, 0x00,
  // a memory of one page
  0x05, 0x03, 0x01, 0x00, 0x01,
  // a mutable i32 global, 0
  0x06, 0x06, 0x01, 0x7f, 0x01, 0x41, 0x00, 0x0b,
  // the global exported as "g"
  0x07, 0x05, 0x01, 0x01, 0x67, 0x03, 0x00,
  // the function's body
  0x0a, 0x19, 0x01, 0x17, 0x00,
  // memory.fill(0, 0, 0)
  0x41, 0x00, 0x41, 0x00, 0x41, 0x00, 0xfc, 0x0b, 0x00,
  // i32.extend8_s(0), dropped
  0x41, 0x00, 0xc0, 0x1a,
  // i32.trunc_sat_f32_s(the f32), 0, the externref
  0x20, 0x00, 0xfc, 0x00, 0x41, 0x00, 0x20, 0x01, 0x0b,
]);

/** Whether `scope`'s workers may be modules: the constructor reads its options' `type` only when it knows it, before
 *  judging the address (one no page may start a worker from, so none starts). */
function moduleWorkers(scope: BrowserScope): boolean {
  const W = scope.Worker;
  if (typeof W !== "function") return false;
  let read = false;
  const options = {
    get type() {
      read = true;
      return "module";
    },
  };
  try {
    new (W as new (url: string, o: object) => { terminate(): void })("blob://", options).terminate();
  } catch {
    // the address refused: what was read is the answer
  }
  return read;
}

/** The table (module head). */
export const NEEDS: readonly Need[] = [
  {
    id: "module_workers",
    at: "start",
    words: "module workers (a worker that loads its code as a module)",
    since: "Chrome and Edge 80, Firefox 114 and Safari 15",
    has: moduleWorkers,
  },
  {
    id: "wasm",
    at: "start",
    words: "WebAssembly's reference types and bulk memory",
    since: "Chrome and Edge 96, Firefox 79 and Safari 15.1",
    has: (scope) => {
      try {
        return typeof scope.WebAssembly?.validate === "function" && scope.WebAssembly.validate(WASM_PROBE);
      } catch {
        return false;
      }
    },
  },
  {
    id: "offscreen_canvas",
    at: "phone",
    words: "OffscreenCanvas (a canvas a worker draws on)",
    since: "Chrome 69, Edge 79, Firefox 105 and Safari 16.4",
    has: (scope) =>
      typeof scope.OffscreenCanvas === "function" &&
      typeof scope.HTMLCanvasElement?.prototype?.transferControlToOffscreen === "function",
  },
];

/** The features `scope` lacks of those wanted by `at` — to start the core, or (`phone`) to show a running phone, which
 *  wants what the core's start does too. */
export function lacking(scope: BrowserScope, at: NeedAt): Need[] {
  return NEEDS.filter((n) => (at === "phone" || n.at === "start") && !n.has(scope));
}

/** What a page says when `missing` is not empty (else null): what this browser cannot do, each feature it lacks and
 *  the first versions that have it (the way on is a newer browser; the page says so beside it when this is its only
 *  view). */
export function lackingWords(missing: readonly Need[], at: NeedAt): string | null {
  if (missing.length === 0) return null;
  const what = at === "phone" ? "run a phone" : "run the emulator";
  const each = missing.map((n) => `${n.words}, which came in ${n.since}`).join("; nor ");
  return `This browser cannot ${what}: it has no ${each}.`;
}
