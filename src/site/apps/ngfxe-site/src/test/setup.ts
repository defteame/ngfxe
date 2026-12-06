// SPDX-License-Identifier: MPL-2.0
// The unit tests' page: Testing Library's matchers and a clean page after each test.
import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

afterEach(() => {
  cleanup();
});
