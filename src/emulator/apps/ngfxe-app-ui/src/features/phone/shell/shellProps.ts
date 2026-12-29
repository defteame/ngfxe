// SPDX-License-Identifier: MPL-2.0
// What a shell of the running phone is drawn from (`./DesktopShell.tsx`, `./TabletShell.tsx`, `./PhoneShell.tsx`): the
// phone, its stage and dialogs as the view made them, the menu's focus memory, the key under the pointer (the status
// bar says it), and how the bars stand (`barsOf`) with their holders.

import type { ReactNode, RefObject } from "react";

import type { Bars } from "../../../shared/layout/shell";
import type { PhoneSession } from "../../../store/store";
import type { MenuFocus } from "../menu/menuFocus";

export interface ShellProps {
  phone: PhoneSession;
  stage: ReactNode;
  overlays: ReactNode;
  focus: MenuFocus;
  focusStage: () => void;
  hover: number | null;
  bars: Bars;
  /** The stage has the view's controls itself: no bar of them under it (a phone's window). */
  ownControls?: boolean;
  /** The immersive view as the page's root has it: on, its bars back for a while (`peek`), or off. */
  immersive: "on" | "peek" | undefined;
  barsTop: RefObject<HTMLDivElement | null>;
  barsBottom: RefObject<HTMLDivElement | null>;
}
