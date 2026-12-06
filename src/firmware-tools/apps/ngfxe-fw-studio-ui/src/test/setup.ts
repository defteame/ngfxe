// SPDX-License-Identifier: MPL-2.0
// Unit tests: Testing Library's matchers, a clean page after each test, and no network (fetch answers 404).
import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

globalThis.fetch = () => Promise.resolve(new Response(null, { status: 404 }));

afterEach(() => {
  cleanup();
});
