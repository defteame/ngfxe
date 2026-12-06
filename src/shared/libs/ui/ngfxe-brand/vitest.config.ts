// SPDX-License-Identifier: MPL-2.0
// The brand's unit tests (Vitest, happy-dom): its modules alone, no page.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "happy-dom",
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
  },
});
