// SPDX-License-Identifier: MPL-2.0
// The Settings menu on the kit's menu (a dropdown under a hovering pointer, an action sheet under a finger): the
// appearance (`./appearance.ts`, shared with the phone's View sheet and the palette): theme (Dark by default, Light,
// System), accent and the phone's stage (Minimal, Screen light, and Phone lights on a phone with signalling lights; the
// default the phone's, a choice kept per model), each kept per browser, plus the density in a development build.
// Then, after a rule, the page's own: the opt-in counts where the environment names
// ngfxe's gateway (off unless turned on: `../../store/counts.ts`); in the desktop app, its update check (on unless
// turned off: `../update`) and *Registries…* (`../image-source`); *Storage…* (`../storage`); last, the project's links
// its bar has no room for (`./LinksMenuItems.tsx`). No *Skin editor…*: Home's bar shows its Skin editor at every width
// (`../chrome/HomeBar.tsx`), and the palette's *Skin editor* opens it too. Opened from one icon button named
// *Settings*; from the top bar, 4 px below its edge.

import { Settings2Icon } from "lucide-react";
import { Fragment, useLayoutEffect, useRef, useState } from "react";

import { APPEARANCE, MenuChoiceGroup } from "@ngfxe/brand/appearance";
import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuLabel,
  MenuSeparator,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { itemsFor } from "@ngfxe/ui-kit/registry";
import { useTheme } from "@ngfxe/ui-kit/ThemeProvider";
import { useApp, useAppStore } from "../../store/context";
import { offeredStages, type AppState } from "../../store/store";
import { COUNTS_LABEL, COUNTS_NOTE } from "../../model/counts/counts";
import { countsOffered } from "../../model/privacy/place";
import { UpdateSettings } from "../update";
import { RegistriesMenuItem } from "../image-source";
import { belowBar } from "../../shared/layout/barHeights";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { appearanceIn } from "./appearance";
import { LinksMenuItems, type AwayLinks } from "./LinksMenuItems";
import { StorageMenuItem } from "../storage";

export { HUE_WORDS } from "@ngfxe/ui-kit/theme";

/** The appearance registrations, the Settings menu's. */
const SETTINGS = appearanceIn<{ s: AppState }, "menu", "Appearance">(({ s }) => s, ["menu"], "Appearance");

/** The appearance groups in order: a development build's density after the accent. */
function Appearance() {
  const store = useAppStore();
  const theme = useTheme();
  // what the groups show, read again as each changes (the items read the store as it is then)
  useApp((s) => s.mode);
  useApp((s) => s.hue);
  useApp((s) => s.stage);
  useApp(offeredStages);
  const own = itemsFor("menu", { s: store.getState() }, SETTINGS);
  const density = itemsFor(
    "menu",
    theme,
    APPEARANCE.filter((r) => r.id === "density"),
  );
  const groups = [...own.filter((g) => g.id !== "stage"), ...density, ...own.filter((g) => g.id === "stage")];
  return groups.map((g, k) => (
    <Fragment key={g.id}>
      {k > 0 ? <MenuSeparator /> : null}
      <MenuChoiceGroup g={g} />
    </Fragment>
  ));
}

/** The opt-in counts where the environment names ngfxe's gateway: a tick with what it sends under it. */
function Counts() {
  const store = useAppStore();
  const counts = useApp((s) => s.counts);
  return (
    <>
      <MenuSeparator />
      <MenuLabel>Privacy</MenuLabel>
      <MenuCheckboxItem
        checked={counts}
        data-setting="counts"
        note={COUNTS_NOTE}
        onSelect={() => {
          store.getState().setCounts(!counts);
        }}
      >
        {COUNTS_LABEL}
      </MenuCheckboxItem>
    </>
  );
}

/** What a bar's rule for the keyboard gives its menus (`../phone/menu/useBarMenu.ts`): the button's part, the menu's. */
interface BarRule {
  button: { onPointerDown: () => void; onKeyDown: () => void };
  onCloseAutoFocus: (e: Event) => void;
}

/** The Settings menu (`className`: its button's own, a bar's finger size where it has one; `links`: the project's links
 *  its bar has no room for; `bar`: the phone's bar's rule for the keyboard as its menus close). */
export function ThemeMenu({
  className,
  links,
  bar,
}: { className?: string | undefined; links?: AwayLinks | undefined; bar?: BarRule | undefined } = {}) {
  // the one test of what the page can send, the privacy texts' too
  const offered = countsOffered();
  // 4 px below the top bar's edge, read once laid out and as the density changes
  const button = useRef<HTMLButtonElement>(null);
  const { density } = useShellLayout();
  const [offset, setOffset] = useState(4);
  useLayoutEffect(() => {
    setOffset(belowBar(button.current));
  }, [density]);
  // open, its button keeps the open fill under every pointer (its tooltip's own state would take the menu's place)
  const [open, setOpen] = useState(false);
  return (
    <Menu open={open} onOpenChange={setOpen}>
      <Tip tip="Settings">
        <MenuTrigger>
          <Button
            ref={button}
            variant="ghost"
            size="icon-sm"
            className={className}
            aria-label="Settings"
            data-popup-open={open ? "" : undefined}
            {...bar?.button}
          >
            <Settings2Icon />
          </Button>
        </MenuTrigger>
      </Tip>
      <MenuContent
        title="Settings"
        sideOffset={offset}
        {...(bar === undefined ? {} : { onCloseAutoFocus: bar.onCloseAutoFocus })}
      >
        <Appearance />
        {offered ? <Counts /> : null}
        <UpdateSettings />
        <MenuSeparator />
        <RegistriesMenuItem />
        <StorageMenuItem />
        {links === undefined ? null : <LinksMenuItems away={links} />}
      </MenuContent>
    </Menu>
  );
}
