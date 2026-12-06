// SPDX-License-Identifier: MPL-2.0
// The DSP the page starts with: which of the core's modules its worker loads; the phone's own DSP code unless the query
// or this browser's kept choice says otherwise. Read by the core's adapter (`./wasm.ts`) and the DSP words
// (`../model/options/dsp.ts`).

import { pageStorage } from "@ngfxe/ui-kit/storage";

import type { DspMode } from "./types";

/** The page's DSP where nothing says otherwise (no `?dsp=`, nothing kept in this browser): the phone's own DSP code. */
export const DEFAULT_DSP: DspMode = "lle";

/** Where the page keeps its DSP choice: per browser, never in a phone's options. */
export const DSP_KEY = "ngfxe.dsp";

/** The DSP the page starts with: `?dsp=hle|lle` (the tests'), else the choice this browser kept, else the phone's own
 *  DSP code. */
export function dspOf(search: string, stored: string | null): DspMode {
  const asked = new URLSearchParams(search).get("dsp");
  if (asked === "hle" || asked === "lle") return asked;
  return stored === "hle" || stored === "lle" ? stored : DEFAULT_DSP;
}

/** This browser's kept DSP choice (refused storage: none). A page whose query asks for one (`?dsp=`) keeps it: the
 *  start page's way to HLE when the LLE module does not start. */
export function storedDsp(search: string): string | null {
  const asked = new URLSearchParams(search).get("dsp");
  if (asked === "hle" || asked === "lle") pageStorage.set(DSP_KEY, asked);
  return pageStorage.get(DSP_KEY);
}
