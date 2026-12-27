// SPDX-License-Identifier: MPL-2.0
// The colour mode's names and the storage keys it is kept under, which the access link page also reads. That page is
// served alone (the only path outside the hosted site's gate, `/pass/`), with what it shares with the app emitted in
// its own folder (`pass/code-….js`), so this module imports nothing. The rest of the appearance is `./theme.ts`, which
// re-exports these.

/** The colour modes: dark (the default — the look is dark-first), light, the system's. */
export const MODES = ["dark", "light", "system"] as const;
export type Mode = (typeof MODES)[number];

/** The key the colour mode is kept under, per browser. */
export const MODE_KEY = "ngfxe.mode";

/** The key the colour mode was kept under before it had its own name (`theme`): read when the new key holds none. */
export const LEGACY_MODE_KEY = "ngfxe.theme";
