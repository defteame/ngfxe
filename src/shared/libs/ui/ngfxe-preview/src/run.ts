// SPDX-License-Identifier: MPL-2.0
// The preview worker's work: the preview module (src/shared/apps/ngfxe-web-preview, put in ../wasm by `cargo xtask web`)
// started from the bytes the page hands it, so the worker itself fetches nothing, and a file decoded at a time.

import { errorText } from "@ngfxe/host-web/text";

import type { Decoded } from "../wasm/ngfxe_web_preview.js";
import type { FromWorker, Refused, ToWorker } from "./messages";

/** What the module's glue exports (`../wasm/ngfxe_web_preview.d.ts`). */
export interface PreviewGlue {
  default: (module: { module_or_path: ArrayBuffer }) => Promise<unknown>;
  decode: (kind: string, file: Uint8Array) => Decoded;
}

/** A worker's own side of its messages. */
export interface Scope {
  onmessage: ((e: MessageEvent<ToWorker>) => void) | null;
  postMessage: (m: FromWorker, transfer: Transferable[]) => void;
}

const REFUSED: readonly Refused[] = ["kind", "too-large", "damaged"];

/** The word a refusal was thrown with; anything else is the module's own failure. */
function whyOf(e: unknown): Refused {
  const word = errorText(e);
  return REFUSED.find((r) => r === word) ?? "failed";
}

async function pictureOf(d: Decoded): Promise<FromWorker & { type: "picture" }> {
  const { width, height, loops, cut, ground } = d;
  const frames: { image: ImageBitmap; ms: number }[] = [];
  for (let i = 0; i < d.frames; i++) {
    const data = new ImageData(new Uint8ClampedArray(d.pixels(i)), width, height);
    frames.push({ image: await createImageBitmap(data), ms: d.ms(i) });
  }
  return { type: "picture", width, height, loops, cut, ground, frames };
}

export function runPreviewWorker(glue: PreviewGlue, scope: Scope): void {
  let ready: Promise<unknown> = Promise.reject(new Error("not started"));
  ready.catch(() => undefined);
  const decode = async (m: ToWorker & { type: "decode" }) => {
    let d: Decoded | null = null;
    try {
      await ready;
      d = glue.decode(m.kind, new Uint8Array(m.bytes));
      const p = await pictureOf(d);
      scope.postMessage(
        p,
        p.frames.map((f) => f.image),
      );
    } catch (e) {
      scope.postMessage({ type: "refused", why: whyOf(e) }, []);
    } finally {
      d?.free();
    }
  };
  scope.onmessage = (e) => {
    const m = e.data;
    if (m.type === "start") {
      ready = glue.default({ module_or_path: m.module });
      ready.catch(() => undefined);
    } else void decode(m);
  };
}
