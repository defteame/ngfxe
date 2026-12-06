// SPDX-License-Identifier: MPL-2.0

// What a Skins page dialog is asked for (the Skins page keeps one at a time).

import type { SkinDraft, SkinPackage } from "@ngfxe/core";

/** What a Skins page dialog is asked for. */
export type SkinAsk =
  | { kind: "new" }
  | { kind: "duplicate"; pkg: SkinPackage }
  | { kind: "rename"; pkg: SkinPackage }
  | { kind: "delete"; pkg: SkinPackage }
  | { kind: "preview"; pkg: SkinPackage; look?: string }
  | { kind: "discard"; draft: SkinDraft };
