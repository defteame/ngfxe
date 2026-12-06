// SPDX-License-Identifier: MPL-2.0
// The token contract's unit tests (Vitest, Node): the schema, the compiler, the checks, and every theme beside it.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "node",
    include: ["src/**/*.test.ts"],
  },
});
