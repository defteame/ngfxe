// SPDX-License-Identifier: MPL-2.0
// `@ngfxe/preview/decoder`: the pictures a browser has no decoder for (an animated GIF's frames, a wireless bitmap), by
// the preview worker (./run.ts). It is started when the first such file is shown and ended when none has been for a
// while. A file at a time: one that takes too long ends the worker, whatever it is doing, and the next file gets a new
// one. Where the worker cannot run (no module beside the page, a trap), the page's own decoders are what is left.

import { WORKER_KINDS } from "./kinds";
import type { FromWorker, ToWorker } from "./messages";
import { MAX_MS, NO_PREVIEW, pageDecoder, PictureProblem, refusedWords, TOO_SLOW } from "./pictures";
import type { Decoder, Picture } from "./pictures";
import type { FileKind } from "./types";

export { WORKER_KINDS };

/** What a worker is to its client. */
export type PreviewWorker = Pick<Worker, "postMessage" | "terminate"> & {
  onmessage: ((e: MessageEvent<FromWorker>) => void) | null;
  onerror: ((e: ErrorEvent) => void) | null;
};

/** How a client starts a worker, and the module's bytes it is handed. */
export interface PreviewHost {
  worker: () => PreviewWorker;
  module: () => Promise<ArrayBuffer>;
}

/** How long a worker with nothing to do is kept, ms. */
const IDLE_MS = 30_000;

/** How long the worker's module may take to come, ms: the files after one wait for it. */
const MODULE_MS = 30_000;

/** A file's answer, or why the worker gave none. */
type Outcome = FromWorker | { type: "slow" };

/** The worker's decoder over `host`; `ms`: how long a file may take; `moduleMs`: how long the module. */
export function workerDecoder(host: PreviewHost, ms = MAX_MS, moduleMs = MODULE_MS): Decoder {
  let running: { worker: PreviewWorker; started: Promise<void> } | null = null;
  let idle: ReturnType<typeof setTimeout> | undefined;
  /** The file before this one, done or given up. */
  let turn: Promise<unknown> = Promise.resolve();

  const end = () => {
    clearTimeout(idle);
    running?.worker.terminate();
    running = null;
  };
  const start = () => {
    const worker = host.worker();
    const started = host.module().then((module) => {
      worker.postMessage({ type: "start", module } satisfies ToWorker, [module]);
    });
    return { worker, started };
  };

  const ask = async (kind: FileKind, bytes: Blob): Promise<Outcome> => {
    clearTimeout(idle);
    running ??= start();
    const { worker, started } = running;
    const file = await new Promise<ArrayBuffer>((ok, fail) => {
      const late = setTimeout(() => {
        fail(new Error("the preview module does not come"));
      }, moduleMs);
      Promise.all([bytes.arrayBuffer(), started])
        .then(([b]) => {
          ok(b);
        }, fail)
        .finally(() => {
          clearTimeout(late);
        });
    });
    return new Promise<Outcome>((ok) => {
      // the worker's time is its own: the module's fetch is not the file's fault
      const late = setTimeout(() => {
        ok({ type: "slow" });
      }, ms);
      const take = (o: Outcome) => {
        clearTimeout(late);
        ok(o);
      };
      worker.onmessage = (e) => {
        take(e.data);
      };
      worker.onerror = () => {
        take({ type: "refused", why: "failed" });
      };
      worker.postMessage({ type: "decode", kind, bytes: file } satisfies ToWorker, [file]);
    });
  };

  const decode = async (kind: FileKind, bytes: Blob): Promise<Picture> => {
    const before = turn;
    let done: () => void = () => undefined;
    turn = new Promise<void>((ok) => {
      done = ok;
    });
    await before;
    let o: Outcome;
    try {
      o = await ask(kind, bytes);
    } catch {
      // the module could not be had, or the worker could not be made
      o = { type: "refused", why: "failed" };
    }
    if (o.type === "slow" || (o.type === "refused" && o.why === "failed")) end();
    else idle = setTimeout(end, IDLE_MS);
    done();
    if (o.type === "picture") return { ...o, photo: false };
    if (o.type === "slow") throw new PictureProblem(TOO_SLOW);
    if (o.why !== "failed") throw new PictureProblem(refusedWords(o.why));
    // the page's own decoder still shows a GIF's first frame
    const left = pageDecoder(kind, bytes);
    if (left === null) throw new PictureProblem(NO_PREVIEW);
    return left;
  };
  return (kind, bytes) => (WORKER_KINDS.includes(kind) ? decode(kind, bytes) : null);
}

/** The browser's decoder: this package's worker, and its module beside the page. */
export function browserDecoder(): Decoder {
  return workerDecoder({
    worker: () => new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name: "ngfxe-preview" }),
    module: async () => {
      const r = await fetch(new URL("../wasm/ngfxe_web_preview_bg.wasm", import.meta.url));
      if (!r.ok) throw new Error(`the preview module: HTTP ${r.status}`);
      return r.arrayBuffer();
    },
  });
}

export type { Decoder };
