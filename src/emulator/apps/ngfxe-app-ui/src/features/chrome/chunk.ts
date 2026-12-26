// SPDX-License-Identifier: MPL-2.0
// A part of the page in a script of its own, loaded the first time it is shown. If it fails to load, the page says why
// (on a gated site after one probe, which tells a changed access code from the rest) and shows nothing in its place,
// never a blank page.

import { lazy, type LazyExoticComponent, type ReactNode } from "react";

import { pageEnv } from "../../core/flags";
import { probeGate, wordsOfProbe } from "../../core/gate";

/** Where the page says that a chunk of its own did not load (the app's banner, set while the app is shown). */
let failed: ((words: string) => void) | null = null;

/** Where a chunk that did not load is said from now on (null: nowhere). */
export function onChunkFailed(say: ((words: string) => void) | null): void {
  failed = say;
}

export function chunk(load: () => Promise<() => ReactNode>): LazyExoticComponent<() => ReactNode>;
export function chunk<P>(load: () => Promise<(props: P) => ReactNode>): LazyExoticComponent<(props: P) => ReactNode>;
export function chunk<P>(load: () => Promise<(props: P) => ReactNode>) {
  return lazy(async (): Promise<{ default: (props: P) => ReactNode }> => {
    try {
      return { default: await load() };
    } catch {
      const words = pageEnv()?.gate ? wordsOfProbe(await probeGate()) : null;
      failed?.(words ?? "Part of the page did not load: reload it.");
      return { default: () => null };
    }
  });
}
