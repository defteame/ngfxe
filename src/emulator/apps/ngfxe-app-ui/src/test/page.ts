// SPDX-License-Identifier: MPL-2.0
// The window a test's page is in: its size, whether its pointer is a finger alone, the glass it fills, and its browser's
// full screen.

import { vi } from "vitest";

/** The test page's window, `width` by `height`, and whether its pointer is a finger alone: a phone's window, which is
 *  its whole glass. `vi.restoreAllMocks` takes back all of it but the size. */
export function page(width: number, height: number, finger = false): void {
  const answers: Record<string, boolean> = finger
    ? { "(hover: hover)": false, "(pointer: coarse)": true, "(any-pointer: fine)": false }
    : {};
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
    const list = real(q);
    const small = window.innerWidth < 640 || (finger && window.innerHeight < 500);
    const answer = q.startsWith("(max-width: 639.98px)") ? small : answers[q];
    Object.defineProperty(list, "matches", { get: () => answer ?? real(q).matches });
    return list;
  });
  resized(width, height);
}

/** The same window in another size: a device that is turned, or a window that is dragged. */
export function resized(width: number, height: number): void {
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({ width, height });
  vi.spyOn(window, "screen", "get").mockReturnValue({ width, height } as Screen);
}

/** The same window turned: a phone's page of another size, `angle` as the system says how far (`page` first). */
export function turnPage(width: number, height: number, angle: 0 | 90 | 270): void {
  const glass = { width: Math.min(width, height), height: Math.max(width, height) };
  vi.spyOn(window, "screen", "get").mockReturnValue({ ...glass, orientation: { angle } } as Screen);
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({ width, height });
  window.dispatchEvent(new Event("resize"));
}

/** A browser that has a full screen, as Android's: given inside a press alone, and refused where it does not `give`.
 *  `end` takes it off the page again. */
export function fullScreenBrowser(gives = true) {
  let on: Element | null = null;
  const say = () => document.dispatchEvent(new Event("fullscreenchange"));
  const request = vi.fn(() => {
    if (!gives) return Promise.reject(new TypeError("not now"));
    on = document.documentElement;
    say();
    return Promise.resolve();
  });
  const exit = vi.fn(() => {
    on = null;
    say();
    return Promise.resolve();
  });
  Object.defineProperty(document, "fullscreenEnabled", { value: true, configurable: true });
  Object.defineProperty(document, "fullscreenElement", { get: () => on, configurable: true });
  Object.defineProperty(document, "exitFullscreen", { value: exit, configurable: true });
  Object.defineProperty(document.documentElement, "requestFullscreen", { value: request, configurable: true });
  const end = () => {
    for (const own of ["fullscreenEnabled", "fullscreenElement", "exitFullscreen"])
      Reflect.deleteProperty(document, own);
    Reflect.deleteProperty(document.documentElement, "requestFullscreen");
  };
  return { request, exit, end };
}
