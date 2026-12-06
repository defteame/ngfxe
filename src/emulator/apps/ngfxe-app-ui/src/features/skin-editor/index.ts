// SPDX-License-Identifier: MPL-2.0
// The skin editor's loader: the rest of the app reaches the editor only through this file. The editor is its own chunk
// (`./SkinEditor.tsx` and what only it imports), fetched the first time it opens, or earlier when a pointer rests on a
// way into it (`prefetchSkinEditor`).

import { asError } from "../../shared/lib/text";

import type { SkinEditor } from "./SkinEditor";

/** The chunk on its way, or loaded; null before the first ask, or after a fetch that failed (asked again then). */
let loading: Promise<typeof SkinEditor> | null = null;

/** The editor's component, its chunk fetched the first time it is asked for. */
export function loadSkinEditor(): Promise<typeof SkinEditor> {
  loading ??= import("./SkinEditor").then(
    (m) => m.SkinEditor,
    (e: unknown) => {
      loading = null;
      throw asError(e);
    },
  );
  return loading;
}

/** The editor's chunk fetched ahead of its opening (a pointer resting on *Edit*); a failure is left to the opening. */
export function prefetchSkinEditor(): void {
  loadSkinEditor().catch(() => undefined);
}
