// SPDX-License-Identifier: MPL-2.0
// Opening files: the host's own dialog where it has one, else the page's picker.

import { type RefObject } from "react";

import { can, type StudioStore } from "../store/store";

/** Opens files: the host's dialog, or the page's picker. */
export function useOpen(store: StudioStore, input: RefObject<HTMLInputElement | null>): () => void {
  return () => {
    const s = store.getState();
    if (can(s, "host_dialogs")) s.send({ type: "pick" });
    else input.current?.click();
  };
}
