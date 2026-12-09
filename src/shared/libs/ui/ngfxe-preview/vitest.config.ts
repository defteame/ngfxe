// SPDX-License-Identifier: MPL-2.0
// The preview's unit tests (Vitest, happy-dom): its modules alone, the decoder given by each test.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "happy-dom",
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
  },
});
