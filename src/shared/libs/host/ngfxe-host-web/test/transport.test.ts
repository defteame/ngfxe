// SPDX-License-Identifier: MPL-2.0
// Where a page runs and whose core it has (../src/transport.ts), by what its host puts on it.

import { afterEach, describe, expect, it } from "vitest";

import { ANDROID_CORE, ANDROID_SHELL, host, inDesktop, nativeCore } from "../src/transport.ts";

const page = globalThis as Record<string, unknown>;

afterEach(() => {
  for (const n of ["__TAURI_INTERNALS__", ANDROID_CORE, ANDROID_SHELL]) Reflect.deleteProperty(page, n);
});

describe("where a page runs", () => {
  it.each([
    { has: [], is: "browser", native: false },
    { has: ["__TAURI_INTERNALS__"], is: "desktop", native: true },
    { has: [ANDROID_SHELL, ANDROID_CORE], is: "android", native: true },
    // the Android app over the page's own core
    { has: [ANDROID_SHELL], is: "android", native: false },
    // a page that has a name of the app's by itself is a browser's
    { has: [ANDROID_CORE], is: "browser", native: false },
  ])("$is, its core the host's own: $native ($has)", ({ has, is, native }) => {
    for (const n of has) page[n] = {};
    expect(host()).toBe(is);
    expect(nativeCore()).toBe(native);
    expect(inDesktop()).toBe(is === "desktop");
  });
});
