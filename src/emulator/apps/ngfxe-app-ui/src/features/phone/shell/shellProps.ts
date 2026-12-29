// SPDX-License-Identifier: MPL-2.0
// What a shell of the running phone is drawn from (`./DesktopShell.tsx`, `./TabletShell.tsx`, `./PhoneShell.tsx`): the
// phone, its stage and dialogs as the view made them, the menu's focus memory, the key under the pointer (the status
// bar says it), and how the bars stand (`barsOf`).

import type { ReactNode } from "react";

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
  /** Full screen, or a phone lying on its side with the page, as the page's root says it: the bars hidden (`on`) or
   *  shown (`barred`). */
  immersive: "on" | "barred" | undefined;
}
