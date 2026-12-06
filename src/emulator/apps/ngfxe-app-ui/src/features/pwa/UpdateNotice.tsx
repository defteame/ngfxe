// SPDX-License-Identifier: MPL-2.0
// *A new version is ready*: the site has a newer build than the page runs (`../../store/install.ts` finds it), shown as
// a toast that stays, with Reload, which lets the newer build take over. Until then the page runs on its own build,
// whole, never on another's files. Not while the skin editor is open (the toast would cover its canvas, a reload close
// it); shown once the person leaves it.

import { useEffect } from "react";
import { useStore } from "zustand";

import { notify } from "@ngfxe/ui-kit/components/sonner";
import { useApp } from "../../store/context";
import { installStore, reloadForUpdate } from "../../store/install";

export const UPDATE_WORDS = { title: "A new version is ready", reload: "Reload" } as const;

export function UpdateNotice() {
  const ready = useStore(installStore, (s) => s.updateReady);
  const editing = useApp((s) => s.route === "skin-editor");
  useEffect(() => {
    if (!ready || editing) return;
    const id = notify.info(UPDATE_WORDS.title, {
      duration: Number.POSITIVE_INFINITY,
      action: { label: UPDATE_WORDS.reload, onClick: reloadForUpdate },
    });
    return () => {
      notify.dismiss(id);
    };
  }, [ready, editing]);
  return null;
}
