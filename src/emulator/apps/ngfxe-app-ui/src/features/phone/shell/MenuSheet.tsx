// SPDX-License-Identifier: MPL-2.0
// The phone's menu on a phone's window (`docs/architecture/ui.md`, the shells): a bottom sheet a finger drags (the
// kit's `BottomSheet`: part of the window or all of it, all only on a sideways window; a flick moves on, a drag down
// closes). Its head is the desktop panel's (`PanelHeader`, the small size): the way Home first, as the desktop's and
// the tablet's bars have it (← Home, asking as Stop asks), then the phone's name and state, and ⋯ (the registry's
// `more` placement: key map, About, credits, Privacy, palette, links), `bar` controls (44 px hit area under a
// finger), ← Home a ghost with its word, ⋯ a ghost icon standing as far from the right as the name from the left. Below, the sections as a tab strip (`../registry/sections.ts`, menu order, icon
// over a short word; under a finger alone Keyboard is the ⋯'s *Keyboard map*, a sub-page with a way back, `sheetTabs`)
// and the section shown, scrolling inside the sheet; the notices the immersive view held at its top. One overlay at a
// time: a head action's dialog or sheet opens as this closes.

import { ArrowLeftIcon, ChevronLeftIcon, EllipsisIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { BottomSheet, BottomSheetContent } from "@ngfxe/ui-kit/patterns/bottom-sheet";
import { Menu, MenuContent } from "@ngfxe/ui-kit/components/menu";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { TabLabel, Tabs, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";
import { titleOf } from "../../../model/options/dsp";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import type { MenuSection, PhoneSession } from "../../../store/store";
import { HeldNotices } from "../menu/HeldNotices";
import { Scroller } from "../menu/Scroller";
import { SectionBody } from "../menu/SectionBody";
import { useSections } from "../menu/useSections";
import { sectionOf, sheetTabs } from "../registry/sections";
import { PlacedItems } from "./PlacedItems";
import { phoneState, STATE_TONE } from "./phoneState";

/** The sheet's detents: part of the window (its head, tabs and the section's top) and all of it; on a sideways window,
 *  all of it alone. */
const DETENTS = [0.62, 1] as const;
const TURNED = [1] as const;

/** The phone's menu sheet while `phone` runs; `focusStage`: where the keyboard goes as it closes. */
export function MenuSheet({ phone, focusStage }: { phone: PhoneSession; focusStage: () => void }) {
  const store = useAppStore();
  const open = useApp((s) => s.menu.sheetOpen);
  const { turned, fingerOnly } = useShellLayout();
  const section = useApp((s) => s.menu.section) ?? "actions";
  const name = useApp((s) => s.library?.phones.find((x) => x.key === phone.key)?.name ?? null);
  // the tabs: the menu's sections, the key map under the ⋯ where the pointer is a finger alone
  const tabs = sheetTabs(useSections(), fingerOnly);
  const tab = tabs.some((t) => t.id === section);
  // the tab shown before a sub-page (the key map, from the ⋯): where its way back goes
  const [lastTab, setLastTab] = useState<MenuSection>("actions");
  if (tab && lastTab !== section) setLastTab(section);
  const back = sectionOf(lastTab);
  const [more, setMore] = useState(false);
  const title = name ?? titleOf(phone.face.title, phone.status);
  const state = phoneState(phone);
  /** What a head action opens, opened as the sheet closes (one overlay at a time). */
  const then = (f: () => void) => () => {
    store.getState().setSheet(false);
    f();
  };
  return (
    <>
      {/* drawn anew as the window turns: it opens at its first detent */}
      <BottomSheet
        key={turned ? "turned" : "upright"}
        open={open}
        onOpenChange={(o) => {
          store.getState().setSheet(o);
        }}
        snapPoints={turned ? TURNED : DETENTS}
      >
        <BottomSheetContent
          title="Menu"
          tall
          data-menu="sheet"
          finalFocus={() => {
            // back to the phone, unless what the head's action opened has the keyboard already
            const at = document.activeElement;
            if (at === null || at === document.body || at.closest('[data-menu="sheet"]')) focusStage();
            return false;
          }}
        >
          <PanelHeader
            size="sm"
            lead={
              // the way Home: asked first (Stop's dialog; a failed phone at once), as the sheet closes
              <Button
                variant="ghost"
                size="bar"
                data-way-home=""
                onClick={then(() => {
                  store.getState().stop();
                })}
              >
                <ArrowLeftIcon /> Home
              </Button>
            }
            title={title}
            state={state}
            tone={STATE_TONE[state]}
            actions={
              // ⋯'s icon as far from the right as the name from the left (the head already pulls its actions by two
              // steps: the rest of ⋯'s inset, never nearer the edge than half a step)
              <span className="-mr-[min(calc((var(--spacing-target)-var(--spacing-icon-xs))/2-var(--spacing)*2),calc(var(--spacing-pad)-var(--spacing)*2.5))] flex items-center gap-1">
                <Button
                  variant="ghost"
                  size="icon-bar"
                  aria-label="More"
                  aria-haspopup="menu"
                  data-sheet-more=""
                  onClick={then(() => {
                    setMore(true);
                  })}
                >
                  <EllipsisIcon />
                </Button>
              </span>
            }
          />
          {/* the sections as a tab strip, every one in sight, icon over word (a section shown that is no tab, the key
              map, leaves none chosen) */}
          <Tabs
            value={section}
            onValueChange={(v) => {
              store.getState().setSheet(true, v as MenuSection);
            }}
          >
            <TabsList variant="strip" aria-label="Menu sections">
              {tabs.map(({ id, words, short, icon: Icon }) => (
                <TabsTrigger key={id} value={id} data-section={id}>
                  <Icon />
                  <TabLabel short={short}>{words}</TabLabel>
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
          {/* a section that is no tab (the key map, from the ⋯): a sub-page whose head goes back to the tab shown
              before */}
          {tab ? null : (
            <PanelHeader
              size="sm"
              title={<span data-section-title="">{sectionOf(section).page ?? sectionOf(section).words}</span>}
              lead={
                <Button
                  variant="ghost"
                  size="icon-bar"
                  aria-label={`Back to ${back.words}`}
                  data-sub-page-back={back.id}
                  onClick={() => {
                    store.getState().setSheet(true, back.id);
                  }}
                >
                  <ChevronLeftIcon />
                </Button>
              }
            />
          )}
          <HeldNotices />
          <div
            role="region"
            aria-label={sectionOf(section).words}
            tabIndex={-1}
            className="min-h-0 flex-1 outline-none"
            data-section-body={section}
          >
            {/* a scroller of its own per section: a section opens at its top */}
            <Scroller key={section}>
              <SectionBody section={section} />
            </Scroller>
          </div>
        </BottomSheetContent>
      </BottomSheet>
      {/* the head's ⋯: an action sheet of its own, as the menu's sheet closes */}
      <Menu open={more} onOpenChange={setMore}>
        <MenuContent title="More">
          <PlacedItems placement="more" />
        </MenuContent>
      </Menu>
    </>
  );
}
