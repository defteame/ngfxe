// SPDX-License-Identifier: MPL-2.0
// The appearance choices, registered once: theme (Dark, Light, System) and accent (the brand's, on every ngfxe page),
// and the phone's stage (Minimal, Screen light, and Phone lights on a phone with signalling lights). The same
// registrations stand in the Settings menu (`./ThemeMenu.tsx`), the phone's View sheet (a phone's window has no
// Settings menu) and the palette, all from the store, so a choice made in one is the others'.

import { modeAndHueIn } from "@ngfxe/brand/appearance";
import type { Compact, Item, Registration } from "@ngfxe/ui-kit/registry";
import { themeOwnHue } from "@ngfxe/ui-kit/ThemeProvider";

import { offeredStages, type AppState } from "../../store/store";
import { STAGE_ICONS, STAGE_WORDS } from "./StageIcon";

/** Each choice's shape in a tight sheet: theme and stage as side-by-side segments, the accent as the system's list. */
const COMPACT: Record<string, Compact> = { theme: "segments", accent: "select", stage: "segments" };

/** The appearance registrations at `placements`, under `menu`, over the state `of` reads from a placement's context. */
export function appearanceIn<C, P extends string, M extends string>(
  of: (ctx: C) => AppState,
  placements: readonly P[],
  menu: M,
): Registration<C, P, M>[] {
  const modeAndHue = modeAndHueIn<C, "menu">(
    (c) => {
      const s = of(c);
      return {
        mode: s.mode,
        hue: s.hue ?? themeOwnHue(),
        setMode: (m) => {
          s.setMode(m);
        },
        setHue: (h) => {
          s.setHue(h);
        },
      };
    },
    ["menu"],
  );
  const stage: Registration<C, P, M> = {
    id: "stage",
    menu,
    kind: "choice",
    label: "Stage",
    at: placements,
    items: (c) => {
      const s = of(c);
      return offeredStages(s).map((st) => ({
        id: `stage-${st}`,
        words: STAGE_WORDS[st],
        icon: STAGE_ICONS[st],
        on: s.stage === st,
        run: () => {
          s.setStage(st);
        },
      }));
    },
  };
  return [
    ...modeAndHue.map((r): Registration<C, P, M> => ({
      id: r.id,
      menu,
      kind: r.kind,
      ...(r.label === undefined ? {} : { label: r.label }),
      ...(COMPACT[r.id] === undefined ? {} : { compact: COMPACT[r.id] }),
      at: placements,
      // its items name no placement of their own: they stand wherever it does
      items: (c) => r.items(c) as readonly Item<P>[],
    })),
    { ...stage, compact: "segments" },
  ];
}
