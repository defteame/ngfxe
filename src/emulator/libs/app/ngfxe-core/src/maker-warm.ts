// SPDX-License-Identifier: MPL-2.0
// A generated module warmed on a maker (./maker-worker.ts) before the core's worker runs it: compiled, instantiated
// over stand-in imports (one page of memory, functions no warming call reaches), and each exported function called once
// with the warming entry (`ngfxe_xlat_wasm::lower::WARM_ENTRY`, u32::MAX as an i32: every generated function returns 0
// at once, before it touches a field, the memory, a link or an import). An engine compiles a function at its first
// call, on the thread that calls it; it keeps one compiled module for a page's workers, so the core's worker, given
// the module compiled here, runs code compiled already instead of compiling it on the phone's thread (measured in
// Chrome 158: 40 functions of 60 KB, first calls 0.1 ms there after warming against 12.9 ms without). Null where the
// engine refuses a step or a function answers otherwise: the core then compiles the bytes itself.

/** A warming call's `entry` (`WARM_ENTRY`, u32::MAX, as the i32 a call passes). */
export const WARM_ENTRY = -1;

/** The stand-in memory every warmed module imports (one page: a generated module asks for one at least). */
let standIn: WebAssembly.Memory | null = null;

/** A function no warming call reaches. */
function unreached(): never {
  throw new Error("a warming call reached an import");
}

/** `bytes` compiled, and each of its functions called once with the warming entry: the compiled module, or null. */
export function warmModule(bytes: Uint8Array<ArrayBuffer>): WebAssembly.Module | null {
  try {
    const module = new WebAssembly.Module(bytes);
    const imports: Record<string, Record<string, WebAssembly.ImportValue>> = {};
    for (const i of WebAssembly.Module.imports(module)) {
      const ns = (imports[i.module] ??= {});
      if (i.kind === "memory") ns[i.name] = standIn ??= new WebAssembly.Memory({ initial: 1 });
      else if (i.kind === "function") ns[i.name] = unreached;
      else return null;
    }
    const instance = new WebAssembly.Instance(module, imports);
    for (const e of WebAssembly.Module.exports(module)) {
      if (e.kind !== "function") continue;
      const f = instance.exports[e.name] as (...a: number[]) => unknown;
      if (f(0, 0, 0, 0, WARM_ENTRY) !== 0n) return null;
    }
    return module;
  } catch {
    return null;
  }
}
