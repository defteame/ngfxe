// SPDX-License-Identifier: MPL-2.0
// The core's worker's settings, carried in the worker's name (the one thing a page gives a module worker before its
// script runs): the client writes it (`workerName`, ../index.ts) and the worker reads it (`workerConfig`: ../worker-lle.ts
// its translator's makers, ../worker-run.ts its built-in sounds' folder). The name's words: `ngfxe-core` (the machine
// module's worker) or `ngfxe-core-lle` (the LLE module's), then the LLE worker's makers — `nomaker` (none: the core
// makes its blocks itself), `rounds`, `warm0`, `makers=N`, `noring` — then `nosecond` (a family's module: no second
// worker for a processor of the phone, ../second.ts), with `why=browser`, `why=few` or `why=lost` where nobody switched it off, or
// `second=modem`, `second=engine` (one for that part alone), or `threads=2`, `threads=3` (so many threads for the
// phone, whatever the computer has free), and `sounds=<URL>` (the folder, URI-encoded).

import type { SecondPart } from "../api.ts";

/** The translator's makers, the LLE worker's (../maker.ts). */
export interface MakerConfig {
  /** Makers started beside the core (`false`: the core makes its blocks itself). */
  on: boolean;
  /** A making may ask a maker for another round (a measurement switch). */
  rounds: boolean;
  /** A warm start's blocks made only when first met (0; left out, the maker's own). */
  warmAhead?: 0;
  /** How many makers (1 to 8; left out, the maker's own count). */
  makers?: number;
  /** The makers' answers through shared memory on an isolated page (`false`: messages alone). */
  ring: boolean;
}

/** A core's worker's settings (module head). */
export interface WorkerConfig {
  maker: MakerConfig;
  /** The processors of the phone that may run on a second worker (../second.ts): all, none or the one named. */
  second: boolean | SecondPart;
  /** The threads a person fixed for the phone, the core's worker among them; left out, as many as there are cores for. */
  threads?: 2 | 3;
  /** Why no processor may, where nobody switched it off: none of the family's phones has been measured in this browser,
   *  the computer has too few processors for them, or a second worker of this page was lost. */
  why?: "browser" | "few" | "lost";
  /** The built-in sounds' folder (an absolute URL); null: none named. */
  sounds: string | null;
}

/** A core's worker's name: `lle` the LLE module's (its makers' words), else the machine module's. */
export function workerName(lle: boolean, config: WorkerConfig): string {
  const m = config.maker;
  const makers = lle
    ? (m.on ? "" : " nomaker") +
      (m.rounds ? " rounds" : "") +
      (m.warmAhead === 0 ? " warm0" : "") +
      (m.makers === undefined ? "" : ` makers=${m.makers}`) +
      (m.ring ? "" : " noring") +
      (config.second === true ? "" : config.second === false ? " nosecond" : ` second=${config.second}`) +
      (config.threads === undefined ? "" : ` threads=${config.threads}`) +
      (config.why === undefined ? "" : ` why=${config.why}`)
    : "";
  const sounds = config.sounds === null ? "" : ` sounds=${encodeURIComponent(config.sounds)}`;
  return `${lle ? "ngfxe-core-lle" : "ngfxe-core"}${makers}${sounds}`;
}

/** A core's worker's settings as its name gives them (no name: the defaults); an unknown word is ignored, and a
 *  `makers=` outside 1 to 8 or a `sounds=` that is not a URL reads as none. */
export function workerConfig(name: string | undefined): WorkerConfig {
  const words = (name ?? "").split(" ");
  const asked = Number(words.find((w) => w.startsWith("makers="))?.slice(7));
  const sounds = words.find((w) => w.startsWith("sounds="));
  let folder: string | null = null;
  if (sounds !== undefined) {
    try {
      folder = new URL(decodeURIComponent(sounds.slice(7))).href;
    } catch {
      folder = null;
    }
  }
  return {
    maker: {
      on: !words.includes("nomaker"),
      rounds: words.includes("rounds"),
      ...(words.includes("warm0") ? { warmAhead: 0 as const } : {}),
      ...(Number.isInteger(asked) && asked >= 1 && asked <= 8 ? { makers: asked } : {}),
      ring: !words.includes("noring"),
    },
    second: words.includes("second=modem")
      ? "modem"
      : words.includes("second=engine")
        ? "engine"
        : !words.includes("nosecond"),
    ...(words.includes("threads=2") ? { threads: 2 as const } : {}),
    ...(words.includes("threads=3") ? { threads: 3 as const } : {}),
    ...(words.includes("why=browser") ? { why: "browser" as const } : {}),
    ...(words.includes("why=few") ? { why: "few" as const } : {}),
    ...(words.includes("why=lost") ? { why: "lost" as const } : {}),
    sounds: folder,
  };
}

/** Leaves on this worker's scope why no processor of the phone runs beside it (`ngfxeThreads`, as ../second.ts has it),
 *  where the client allows none (`WorkerConfig.second`): for the line on the phone's threads in its log. */
export function sayAlone({ second, why }: WorkerConfig): void {
  if (second !== false) return;
  const scope = globalThis as unknown as { ngfxeThreads?: () => { beside: number; why: string } };
  scope.ngfxeThreads ??= () => ({ beside: 0, why: why ?? "off" });
}
