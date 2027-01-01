// SPDX-License-Identifier: MPL-2.0
// Android's Back in the Android app: it closes one thing at a time, and never stops a phone or asks.
//
// 1. An overlay open (a question, a dialog, a menu, a sheet): the topmost, as Escape closes it, so a question is
//    answered as by *Cancel*.
// 2. The skin editor: the skins, by its own way back, which keeps a change as a draft first.
// 3. Another page that is not the start page, with no phone running (a model's, the Skins page): the start page.
// 4. Nothing of these: Android puts the app away, as its Home gesture does, and a running phone stands until the app is
//    back.
//
// The shell has to know before the press whose it is (Android shows where a Back gesture leads while it is drawn), so
// the page says so at each change (`!back page`, `!back away`).

import { useEffect, useSyncExternalStore } from "react";

import { onShellBack, tellShell } from "@ngfxe/host-web/transport";
import { onOverlays, openOverlays, overlayOpen } from "@ngfxe/ui-kit/overlay";

import { wayBack } from "../shared/wayBack";
import { useApp, useAppStore } from "../store/context";
import type { AppState } from "../store/store";

/** What Back does now. */
export type Back = "overlay" | "skins" | "home" | "away";

/** What Back does on a page at `route`, with a phone running or none, and an overlay open or none. */
export function backDoes(at: { overlay: boolean; route: AppState["route"]; running: boolean }): Back {
  if (at.overlay) return "overlay";
  if (at.running || at.route === "home") return "away";
  return at.route === "skin-editor" ? "skins" : "home";
}

/** Closes the topmost overlay as Escape does. */
function closeOverlay(): void {
  const top = openOverlays().at(-1);
  top?.el.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true }),
  );
}

/** Back's part of the page (module head), in the Android app; elsewhere there is no shell to tell or to hear. */
export function useAndroidBack(): void {
  const store = useAppStore();
  const overlay = useSyncExternalStore(onOverlays, () => overlayOpen());
  const does = useApp((s) => backDoes({ overlay, route: s.route, running: s.phone !== null }));
  useEffect(() => {
    tellShell(does === "away" ? "!back away" : "!back page");
  }, [does]);
  useEffect(
    () =>
      onShellBack(() => {
        // as it is at the press, not as it was drawn
        const s = store.getState();
        const now = backDoes({ overlay: overlayOpen(), route: s.route, running: s.phone !== null });
        if (now === "overlay") closeOverlay();
        else if (now === "home") s.goHome();
        else if (now === "skins") {
          const way = wayBack();
          if (way) way();
          else s.closeSkinEditor();
        }
      }),
    [store],
  );
}
