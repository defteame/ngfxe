// SPDX-License-Identifier: MPL-2.0
// The kit's unit tests (Vitest, happy-dom): its modules alone, no page of either app.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "happy-dom",
    include: ["src/**/*.test.{ts,tsx}", "build/**/*.test.ts"],
    restoreMocks: true,
  },
});
