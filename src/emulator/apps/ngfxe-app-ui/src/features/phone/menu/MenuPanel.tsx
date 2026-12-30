// SPDX-License-Identifier: MPL-2.0
// The menu's panel beside its rail at the stage's left on the desktop (`./MenuRail.tsx`; `docs/architecture/ui.md`, the
// shells): the section the rail marks, under the kit's panel head, and its body. Only the section shown renders, so a
// hidden panel or another section costs nothing per status report. The notices the full screen held stand at its
// top. A newly chosen section's body comes in with a short fade (the kit's `Reveal`), at its top, and fills the panel's
// height.
//
// Three surfaces tell head, body and control apart: the head and rail are the panel's own (`--menu-bar`); the body is
// the kit's well (`./Scroller.tsx`), a step darker, under the head's hairline; controls on it stand on
// `--menu-control`.
//
// Its head holds the section's name and, where the panel is a modal sheet, the drawer's close (`actions`).
//
// A section asked for from elsewhere (a status bar meter, a menu, the palette, a shortcut) is shown and takes focus to
// its body, but where a pointer asked for it docked beside the phone (`./menuFocus.ts`). The store's `menu.asked`
// counts the askings; the view's `MenuFocus` remembers the last answered, so a panel drawn anew answers it once.

import { memo, useEffect, type ReactNode } from "react";

import { Reveal } from "@ngfxe/ui-kit/components/motion";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { useApp } from "../../../store/context";
import { sectionOf } from "../registry/sections";
import { HeldNotices } from "./HeldNotices";
import { askedSection, type MenuFocus } from "./menuFocus";
import { Scroller } from "./Scroller";
import { SectionBody } from "./SectionBody";
import { useSectionShown } from "./useSections";

/** The panel: `focus`, the view's focus memory; `kept`, kept on the page while hidden (drawn ahead, out of sight,
 *  marked so); `actions`, its head's. */
export const MenuPanel = memo(function MenuPanel({
  focus,
  kept = false,
  actions,
}: {
  focus: MenuFocus;
  kept?: boolean;
  actions?: ReactNode;
}) {
  const section = useSectionShown();
  const asked = useApp((s) => s.menu.asked);
  const running = useApp((s) => s.phone !== null);

  // a section asked for from elsewhere: focus to its body, where it takes it, once per asking
  useEffect(() => {
    if (!focus.asked(asked)) return;
    askedSection()?.focus({ preventScroll: true });
  }, [asked, focus]);

  if (!running) return null;
  const { words } = sectionOf(section);
  return (
    <div
      className="flex min-h-0 min-w-0 flex-1 flex-col bg-(--menu-bar)"
      data-menu={kept ? "kept" : "expanded"}
      data-menu-open={section}
    >
      <PanelHeader title={words} actions={actions} />
      {/* the notices the full screen held, at the top */}
      <HeldNotices />
      <div
        role="region"
        aria-label={words}
        tabIndex={-1}
        className="min-h-0 flex-1 outline-none"
        data-section-body={section}
      >
        {/* a scroller of its own per section: a section opens at its top, and keeps its place while it stays open */}
        <Scroller key={section}>
          {/* a newly chosen section's body fades in (not as the panel first shows) and fills the panel's height, so the
              log reaches its foot */}
          <Reveal id={section} className="flex flex-1 flex-col">
            <SectionBody section={section} />
          </Reveal>
        </Scroller>
      </div>
    </div>
  );
});
