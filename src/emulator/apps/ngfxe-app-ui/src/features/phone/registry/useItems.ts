// SPDX-License-Identifier: MPL-2.0
// The running phone's commands as its views read them (`./commands.ts`): what a placement shows now, drawn again only
// when that changed (`samePlaced`), not at every status report; each item run by its id in the context of the moment it
// runs (`PHONE_COMMANDS.execute`), never a render's closure. A placement reads it only while shown, so a closed menu
// costs nothing.

import { useMemo } from "react";
import { useStore } from "zustand";

import { readLayout } from "@ngfxe/ui-kit/layout";
import { samePlaced } from "@ngfxe/ui-kit/registry";
import { inDesktop, siteOf } from "../../../core/env";
import { pageEnv } from "../../../core/flags";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { menuMode, shellOf } from "../../../shared/layout/shell";
import { layoutWindow } from "../../../shared/layout/window";
import { useAppSame, useAppStore } from "../../../store/context";
import { installStore } from "../../../store/install";
import type { AppState } from "../../../store/store";
import { fullNow, fullOffered, useFullOffered } from "../immersive";
import { PHONE_COMMANDS, type Ctx, type Placed, type Placement } from "./commands";

/** What the commands read besides the state: the full screen, the menus' shape, the project's links and the app
 *  style (the theme provider's themes and choice). */
export function useAround(): Omit<Ctx, "s"> {
  const full = useFullOffered();
  const { menu, coarse: finger } = useShellLayout();
  const narrow = menu === "sheet";
  const desktop = inDesktop();
  const site = desktop ? null : siteOf(pageEnv());
  const android = useStore(installStore, (s) => s.android !== null);
  return useMemo(
    () => ({ full, narrow, finger, links: desktop ? null : { site, android } }),
    [full, narrow, finger, desktop, site, android],
  );
}

/** `useAround` outside a render (for a key's command), as the window and state stand now: the menus' shape by the
 *  window's size alone. */
export function aroundNow(s: AppState): Omit<Ctx, "s"> {
  const w = layoutWindow();
  const narrow = menuMode(w.width, w.height) === "sheet";
  const { touch, android } = installStore.getState();
  const desktop = inDesktop();
  const phoneWindow = shellOf(readLayout(), desktop ? "desktop" : "web") === "phone";
  return {
    full: fullOffered(phoneWindow) ? fullNow(s, phoneWindow) : null,
    narrow,
    finger: touch,
    links: desktop ? null : { site: siteOf(pageEnv()), android: android !== null },
  };
}

/** What `placement` shows now, each item run by its id when it runs; `flat`: drawn with no submenus (the kit's menu). */
export function useItems(placement: Placement, { flat = false }: { flat?: boolean } = {}): Placed[] {
  const store = useAppStore();
  const shell = useAround();
  const around = useMemo(() => (flat ? { ...shell, flat } : shell), [shell, flat]);
  const placed = useAppSame((s) => PHONE_COMMANDS.placed(placement, { ...around, s }), samePlaced);
  return useMemo(
    () =>
      placed.map((g) => ({
        ...g,
        items: g.items.map((i) => ({
          ...i,
          run: () => {
            PHONE_COMMANDS.execute(i.id, { ...around, s: store.getState() }, placement);
          },
        })),
      })),
    [placed, around, store, placement],
  );
}
