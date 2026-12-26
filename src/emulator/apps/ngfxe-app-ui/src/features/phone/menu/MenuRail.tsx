// SPDX-License-Identifier: MPL-2.0
// The menu's rail at the stage's left on the desktop (`docs/architecture/ui.md`, the shells): at its top the panel's
// toggle, in a block as tall as the panel's head (one hairline under both), with the count of notices the immersive
// view held; then the sections' icons (`../registry/sections.ts`), the one shown in the text's colour on the kit's
// `SlideMark`, a grey that moves between them, the others in the secondary colour (navigation takes no hue). Under the
// comfortable density each icon has its short word, so no section is named by a tooltip alone. While the panel is
// hidden, a quiet mark at the rail's left edge stands by the section it would show. A click on a section shows the
// panel there; on the one shown, hides it. Up and Down move between icons, Home and End to the ends. Hidden with the
// pointer, the panel gives the keyboard back to the phone, whose keys come next; hidden with the keyboard, the button
// keeps it (`./useMenuClosed.ts`: the drawer's and the sheet's).

import { PanelLeftCloseIcon, PanelLeftOpenIcon } from "lucide-react";
import { memo, type KeyboardEvent, type MouseEvent } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { SlideMark } from "@ngfxe/ui-kit/components/motion";
import { useHeldNotices } from "@ngfxe/ui-kit/components/sonner";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { HeldBadge } from "../shell/HeldBadge";
import { useSections, useSectionShown } from "./useSections";

/** The rail; `shown`: the panel stands beside it (docked, or in its sheet); `focusStage`: the keyboard to the phone. */
export const MenuRail = memo(function MenuRail({ shown, focusStage }: { shown: boolean; focusStage: () => void }) {
  const store = useAppStore();
  const section = useSectionShown();
  const running = useApp((s) => s.phone !== null);
  const sections = useSections();
  const { unseen } = useHeldNotices();
  const worded = useShellLayout().density === "comfortable";
  if (!running) return null;
  const words = shown ? "Hide menu" : "Show menu";
  const named = unseen > 0 ? `${words} (${String(unseen)} new ${unseen === 1 ? "notice" : "notices"})` : words;
  const hide = (e: MouseEvent) => {
    store.getState().setMenu(false);
    // a click of the pointer's: a key's has no count
    if (e.detail > 0) focusStage();
  };
  const move = (e: KeyboardEvent<HTMLElement>) => {
    const to =
      e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : e.key === "Home" ? "first" : e.key === "End" ? "last" : 0;
    if (to === 0) return;
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>("button[data-section]")];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const next = to === "first" ? 0 : to === "last" ? all.length - 1 : (at + to + all.length) % all.length;
    e.preventDefault();
    all[next]?.focus();
  };
  return (
    <nav
      // a notch at the window's left (landscape): the rail's surface reaches the edge, its icons clear of it
      className="flex min-h-0 w-[calc(var(--chrome-rail)+env(safe-area-inset-left,0px))] shrink-0 flex-col overflow-x-hidden overflow-y-auto bg-(--menu-bar) pl-[env(safe-area-inset-left,0px)] hairline-r"
      aria-label="Menu sections"
      data-menu="rail"
      data-worded={worded ? "" : undefined}
      onKeyDown={move}
    >
      {/* the toggle's block, the panel head's height: one hairline under both */}
      <div
        className="relative flex min-h-panel-head w-full shrink-0 items-center justify-center hairline-b"
        data-rail-head=""
      >
        <Tip tip={named} side="right">
          <span className="relative inline-flex">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={named}
              aria-expanded={shown}
              data-menu-toggle=""
              onClick={(e) => {
                if (shown) hide(e);
                else store.getState().setMenu(true);
              }}
            >
              {shown ? <PanelLeftCloseIcon /> : <PanelLeftOpenIcon />}
            </Button>
            {unseen > 0 ? <HeldBadge n={unseen} className="-top-1 -right-1" /> : null}
          </span>
        </Tip>
      </div>
      <div className="relative flex flex-col items-center gap-1 py-2">
        {/* the section shown, while the panel is: the mark under its icon, moving to the next */}
        {shown ? <SlideMark /> : null}
        {sections.map(({ id: s, words: name, short, icon: Icon }) => {
          const current = s === section;
          const pick = (e: MouseEvent) => {
            if (current && shown) hide(e);
            else store.getState().setMenu(true, s);
          };
          return (
            <span
              key={s}
              className={cn(
                "relative flex w-full justify-center",
                // its button's colour at rest (the kit's ghost button and the worded one take their place's)
                current ? "text-foreground" : "text-muted-foreground",
                worded && "px-1",
              )}
            >
              {/* the section the panel would show, while hidden: a quiet mark at the rail's left edge */}
              {current && !shown ? (
                <span
                  aria-hidden="true"
                  className="absolute top-1/2 left-0 h-4 w-[3px] -translate-y-1/2 rounded-r-full bg-muted-foreground"
                  data-rail-mark=""
                />
              ) : null}
              {/* no tooltip where the word in sight is the whole name */}
              <Tip tip={name} side="right" off={worded && short === name}>
                {worded ? (
                  // the icon over its short word (the whole name its accessible one)
                  <button
                    type="button"
                    aria-label={name}
                    aria-current={current ? "true" : undefined}
                    data-section={s}
                    onClick={pick}
                    className={cn(
                      interactive({ focus: "inside", fill: "quiet", hit: true }),
                      "relative flex min-h-target w-full flex-col items-center justify-center gap-0.5 rounded-md px-0.5 py-1.5 transition-colors duration-(--dur-fast) not-disabled:hover:text-hover-foreground",
                    )}
                  >
                    <Icon />
                    <span aria-hidden="true" className="max-w-full truncate text-micro">
                      {short}
                    </span>
                  </button>
                ) : (
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={name}
                    aria-current={current ? "true" : undefined}
                    data-section={s}
                    onClick={pick}
                  >
                    <Icon />
                  </Button>
                )}
              </Tip>
            </span>
          );
        })}
      </div>
    </nav>
  );
});
