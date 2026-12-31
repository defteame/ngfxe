// SPDX-License-Identifier: MPL-2.0
// Warming on a maker (src/maker-warm.ts, src/maker.ts): a generated module is compiled there and each of its functions
// called once with the warming entry, over stand-in imports whatever the module imports (the optional ones too), and
// the compiled module comes back; a function that does not return 0 at once, or bytes the engine refuses, give none.
// And the pool's warmings: each warmed module taken by its own channel's `warmed` alone, under the executor's ticket;
// none where a maker stops (the core then compiles the bytes itself); none left for a channel closed.

import { afterEach, describe, expect, it } from "vitest";

import { useMaker } from "../src/maker.ts";
import { WARM_ENTRY, warmModule } from "../src/maker-warm.ts";

/** A module shaped as the translator's (`ngfxe_xlat_wasm::lower`'s ABI): memory `x.m` and `imported` functions of
 *  module `x` imported, `functions` functions `(i32 × 5) -> i64` exported as `b0`, `b1`, …, each returning 0 for the
 *  warming entry and else trapping (`unreachable`, where a real block would touch the memory), or returning
 *  `warmAnswer` for it when given. */
function generated(functions: number, imported: number, warmAnswer = 0): Uint8Array<ArrayBuffer> {
  const u32 = (v: number) => {
    const o: number[] = [];
    do {
      let b = v & 0x7f;
      v >>>= 7;
      if (v) b |= 0x80;
      o.push(b);
    } while (v);
    return o;
  };
  const str = (s: string) => [...u32(s.length), ...new TextEncoder().encode(s)];
  const section = (id: number, body: number[]) => [id, ...u32(body.length), ...body];
  const vec = (items: number[][]) => [...u32(items.length), ...items.flat()];
  // type 0: the block's; type 1: an import's (i32, i64, i64) -> i64
  const types = section(
    1,
    vec([
      [0x60, 5, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7e],
      [0x60, 3, 0x7f, 0x7e, 0x7e, 1, 0x7e],
    ]),
  );
  const names = [
    "port_read",
    "port_write",
    "far_read",
    "log_write",
    "fill",
    "cross",
    "far_read2",
    "waits",
    "far_write",
    "ask",
    "jump",
  ];
  const imports = section(
    2,
    vec([[...str("x"), ...str("m"), 2, 0, 1], ...names.slice(0, imported).map((n) => [...str("x"), ...str(n), 0, 1])]),
  );
  const funcs = section(3, vec(Array.from({ length: functions }, () => [0])));
  const exports = section(
    7,
    vec(Array.from({ length: functions }, (_, i) => [...str(`b${i}`), 0, ...u32(imported + i)])),
  );
  // local.get 4; i32.const -1; i32.eq; if; i64.const ANSWER; return; end; unreachable; end
  const body = [0, 0x20, 4, 0x41, 0x7f, 0x46, 0x04, 0x40, 0x42, warmAnswer & 0x3f, 0x0f, 0x0b, 0x00, 0x0b];
  const code = section(10, vec(Array.from({ length: functions }, () => [...u32(body.length), ...body])));
  return new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, ...types, ...imports, ...funcs, ...exports, ...code]);
}

describe("a module warmed on a maker", () => {
  it("compiles, calls each function once with the warming entry, and gives the compiled module", () => {
    expect(WARM_ENTRY).toBe(-1);
    for (const imported of [6, 7, 9, 11]) {
      const m = warmModule(generated(5, imported));
      expect(m).toBeInstanceOf(WebAssembly.Module);
      if (m === null) return;
      expect(WebAssembly.Module.exports(m).map((e) => e.name)).toEqual(["b0", "b1", "b2", "b3", "b4"]);
    }
  });

  it("gives none for a function that does not return 0 at once, or bytes the engine refuses", () => {
    expect(warmModule(generated(3, 6, 1))).toBeNull();
    expect(warmModule(new Uint8Array([0, 0x61, 0x73, 0x6d, 2, 0, 0, 0]))).toBeNull();
  });
});

/** A maker's worker as the pool sees it: what was posted to it. */
class FakeWorker {
  posted: unknown[] = [];
  onmessage: ((ev: MessageEvent) => void) | null = null;
  onerror: ((ev: ErrorEvent) => void) | null = null;
  postMessage(m: unknown): void {
    this.posted.push(m);
  }
}

describe("the pool's warmings", () => {
  const g = globalThis as { ngfxeXlatMaker?: unknown };
  afterEach(() => {
    delete g.ngfxeXlatMaker;
  });

  it("hands a module to warm to the maker holding the least, and its answer to its own channel alone", () => {
    const [a, b] = [new FakeWorker(), new FakeWorker()];
    const hook = useMaker([a as unknown as Worker, b as unknown as Worker], { ring: false });
    const one = hook.open(1);
    const two = hook.open(1);
    expect(hook.post(5, new Uint8Array([1]), one)).toBe(true);
    // the first maker holds a making: the warming goes to the second
    expect(hook.warm(41, new Uint8Array([7, 7]), two)).toBe(true);
    expect(a.posted).toHaveLength(1);
    const w = b.posted[0] as { warm: number; bytes: Uint8Array };
    expect(w.bytes).toEqual(new Uint8Array([7, 7]));
    // nothing back yet; the making waits as before and the warming does not count as waiting on the loop
    expect(hook.warmed(two)).toBeUndefined();
    expect(hook.waiting).toBe(1);
    const module = new WebAssembly.Module(generated(1, 6));
    b.onmessage?.({ data: { warmed: w.warm, module } } as MessageEvent);
    expect(hook.warmed(one)).toBeUndefined();
    expect(hook.warmed(two)).toEqual([41, module]);
    expect(hook.warmed(two)).toBeUndefined();
    // a warmed module the maker could not make: none, under its ticket
    expect(hook.warm(42, new Uint8Array([8]), one)).toBe(true);
    const w2 = (b.posted.at(-1) ?? a.posted.at(-1)) as { warm: number };
    for (const x of [a, b]) x.onmessage?.({ data: { warmed: w2.warm, module: null } } as MessageEvent);
    expect(hook.warmed(one)).toEqual([42, null]);
  });

  it("answers none for what a stopped maker held, and drops a closed channel's", () => {
    const m = new FakeWorker();
    const hook = useMaker([m as unknown as Worker], { ring: false });
    const one = hook.open(2);
    const two = hook.open(2);
    expect(hook.warm(1, new Uint8Array([1]), one)).toBe(true);
    expect(hook.warm(2, new Uint8Array([2]), two)).toBe(true);
    hook.close(two);
    m.onmessage?.({ data: { dead: true } } as MessageEvent);
    expect(hook.warmed(one)).toEqual([1, null]);
    expect(hook.warmed(two)).toBeUndefined();
    expect(hook.alive).toBe(false);
    // no maker left: nothing is taken, and the core compiles its modules itself
    expect(hook.warm(3, new Uint8Array([3]), one)).toBe(false);
  });
});
