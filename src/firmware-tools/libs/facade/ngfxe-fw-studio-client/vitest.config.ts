// SPDX-License-Identifier: MPL-2.0
// `@ngfxe/fw-studio-client`'s tests (Vitest, `npm run test`): Vitest's defaults, but the time a test and a hook may
// take, as the app's configuration has it.

import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // the gate's host is shared (other packages' builds and audits run beside): a test's own waits are short, its
    // budget is not
    testTimeout: 30000,
    hookTimeout: 30000,
  },
});
