// SPDX-License-Identifier: MPL-2.0
// The desktop's top bar while a phone runs (`docs/architecture/ui.md`, the shells): at its left the wordmark, the way
// back as the other pages have it (← All phones, `../../chrome/BarCrumb.tsx`, with no title: the phone's name is in the
// bar's middle; it asks as Stop asks) and, after a rule, the phone's menus (`../menu/MenuBar.tsx`; on a tablet the same
// menus as sheets); in its middle the phone's name (a click opens its Configuration) and its state (the only place it
// shows); at its right the links (Guide, Privacy, Credits, the website, the source, *Try other projects*), each its
// words alone, and, after a rule, the palette's hint and Settings. Where the menu is a sheet over the page, its toggle
// leads the bar. As the bar narrows (container queries) the links give way whole, each in its Help menu: *Try other
// projects* first (under a 108 rem bar, a window of about 1750 px, where it would crowd the phone's name or push it off
// the window's centre), then the website and the source under 80 rem, Credits under 64 rem and Guide under 56 rem;
// where it still has no room, measured (`../../chrome/giveWay.ts`), Credits first, then Guide; then the menus stand as
// near to each other as the links do; then the way back's words, the palette's hint (Ctrl+K opens it), *Overrides*, the
// environment's name and Privacy (the palette has it). The name shows whole or not at all (`./nameRoom.ts`); left out,
// its state's badge stays, clickable, the name its tooltip with the model, firmware and speed.

import { PanelLeftIcon } from "lucide-react";
import { memo, useLayoutEffect, useRef, useState, type RefObject } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Separator } from "@ngfxe/ui-kit/components/form";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { PaletteHint } from "@ngfxe/ui-kit/components/palette-hint";
import { useHeldNotices, useToastOverBar } from "@ngfxe/ui-kit/components/sonner";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { titleOf } from "../../../model/options/dsp";
import { useApp, useAppStore } from "../../../store/context";
import { phoneName } from "../../../store/phones";
import type { PhoneSession } from "../../../store/store";
import { BarCrumb, Brand, HomeWay, ProjectLinks, TopBar, useGiveWay, usePaletteHint } from "../../chrome";
import { ThemeMenu } from "../../theme";
import { Menu, MenuContent, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { MenuBar } from "../menu/MenuBar";
import { useBarMenu } from "../menu/useBarMenu";
import { MENUS } from "../registry/commands";
import { PlacedItems } from "./PlacedItems";
import { StatusBadge } from "@ngfxe/ui-kit/components/status";
import { HeldBadge } from "./HeldBadge";
import { nameShows } from "./nameRoom";
import { phoneState, STATE_TONE } from "./phoneState";
import { boxOf, useToastBand } from "../stage/toastBands";
import type { ToastBox } from "@ngfxe/ui-kit/components/sonner";

/** How many of the bar's parts may give way where it has no room (`useGiveWay`), in order: Credits, Guide, the room
 *  between the menus, the way back's words, the palette's hint, *Overrides*, the environment's name, Privacy. */
const GIVE_WAY = 8;

/** Running, Paused, Starting or Stopped by a failure, as a badge beside the phone's name. */
function StatePill({ phone }: { phone: PhoneSession }) {
  const words = phoneState(phone);
  return (
    <StatusBadge tone={STATE_TONE[words]} className="shrink-0" data-phone-state={words}>
      {words}
    </StatusBadge>
  );
}

/** The way back, as the other pages' bars have it: ← All phones, with no title (the name in the bar's middle says which
 *  phone). It is Stop: asked first (Stop's dialog; a failed phone at once), then the phone stops and Home returns. Its
 *  words where the bar has room (`worded`), else its icon alone. */
const WayHome = memo(function WayHome({ worded }: { worded: boolean }) {
  const store = useAppStore();
  return (
    // the rule after the wordmark and the way back as far apart as on the other pages' bars
    <span className="-ml-0.5 flex min-w-0 items-center gap-2">
      <BarCrumb>
        <HomeWay
          bare={worded ? "never" : "always"}
          onClick={() => {
            store.getState().stop();
          }}
        />
      </BarCrumb>
    </span>
  );
});

/** The menu's toggle where the menu is a sheet over the page (with the count of notices the immersive view held). */
const MenuToggle = memo(function MenuToggle({ shown }: { shown: boolean }) {
  const store = useAppStore();
  const { unseen } = useHeldNotices();
  const words = shown ? "Hide menu" : "Show menu";
  const named = unseen > 0 ? `${words} (${String(unseen)} new ${unseen === 1 ? "notice" : "notices"})` : words;
  return (
    <Tip tip={named}>
      <span className="relative -ml-1 inline-flex shrink-0">
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={named}
          aria-pressed={shown}
          data-menu-toggle="bar"
          onClick={() => {
            store.getState().setMenu(!shown);
          }}
        >
          <PanelLeftIcon />
        </Button>
        {unseen > 0 ? <HeldBadge n={unseen} className="-top-1 -right-1" /> : null}
      </span>
    </Tip>
  );
});

/** The phone's name with its Configuration a click away, and its state; `shows`: the name in sight (else the state's
 *  badge alone, carrying the click and the name). */
function Name({ phone, shows }: { phone: PhoneSession; shows: boolean }) {
  const store = useAppStore();
  const title = titleOf(phone.face.title, phone.status);
  const name = useApp((s) => phoneName(s, phone.key));
  const label = name ?? title;
  const pill = <StatePill phone={phone} />;
  return (
    <>
      <h1 className="relative flex min-w-0 text-body font-medium">
        {/* the name's whole width, measured out of the bar's flow */}
        <span aria-hidden="true" className="invisible absolute whitespace-nowrap" data-name-measure="">
          {label}
        </span>
        <Tip tip={label} note={title === label ? undefined : title}>
          {/* the small control's height whatever the theme's line, its words cut short in it; a finger's 44 px hit area
              above and below where one can touch */}
          <button
            type="button"
            className={cn(
              interactive({ fill: "quiet" }),
              "relative inline-flex h-control-sm min-w-0 items-center rounded-md px-1.5 transition-colors duration-(--dur-fast) after:absolute after:inset-x-0 after:-inset-y-[max(var(--spacing-hit),calc((var(--spacing-target)-var(--spacing-control-sm))/2))]",
            )}
            data-phone-name=""
            {...(shows ? {} : { "aria-label": label, "data-name-hidden": "" })}
            onClick={() => {
              store.getState().setMenu(true, "config");
            }}
          >
            {/* the badge alone stands over the button's padding, else its cell would cut it by as much */}
            {shows ? <span className="min-w-0 truncate">{label}</span> : <span className="-mx-1.5 flex">{pill}</span>}
          </button>
        </Tip>
      </h1>
      {shows ? pill : null}
    </>
  );
}

/** Whether the bar has room for the name: the room between its leading and trailing controls (each at its own width),
 *  less the gaps, the badge and the button's padding; measured as the bar or the name changes. */
function useNameRoom(
  lead: RefObject<HTMLElement | null>,
  trail: RefObject<HTMLElement | null>,
  cell: RefObject<HTMLElement | null>,
): boolean {
  const [shows, setShows] = useState(true);
  useLayoutEffect(() => {
    const measure = () => {
      const l = lead.current;
      const t = trail.current;
      const c = cell.current;
      const bar = c?.parentElement;
      if (!l || !t || !c || !bar) return;
      const shown = (el: Element) => [...el.children].map((e) => e.getBoundingClientRect()).filter((r) => r.width > 0);
      const left = shown(l);
      const right = shown(t);
      const from = left.length > 0 ? Math.max(...left.map((r) => r.right)) : l.getBoundingClientRect().left;
      const to = right.length > 0 ? Math.min(...right.map((r) => r.left)) : t.getBoundingClientRect().right;
      const gap = parseFloat(getComputedStyle(bar).columnGap) || 0;
      const inner = parseFloat(getComputedStyle(c).columnGap) || 0;
      const pill = c.querySelector("[data-phone-state]")?.getBoundingClientRect().width ?? 0;
      const button = c.querySelector<HTMLElement>("[data-phone-name]");
      const pad = button
        ? (parseFloat(getComputedStyle(button).paddingLeft) || 0) +
          (parseFloat(getComputedStyle(button).paddingRight) || 0)
        : 0;
      const whole = c.querySelector("[data-name-measure]");
      const full = whole?.getBoundingClientRect().width ?? 0;
      setShows(nameShows(to - from - 2 * gap - inner - pill - pad, full));
    };
    measure();
    if (typeof ResizeObserver !== "function") return;
    const ro = new ResizeObserver(measure);
    for (const el of [
      lead.current,
      trail.current,
      cell.current?.parentElement,
      cell.current?.querySelector("[data-name-measure]"),
    ]) {
      if (el) ro.observe(el);
    }
    return () => {
      ro.disconnect();
    };
  }, [lead, trail, cell]);
  return shows;
}

/** A tablet's menus: the same menus as titles, each opening a sheet (the kit's menu as an action sheet under a finger);
 *  no menu bar. */
function TouchMenus({ close }: { close: boolean }) {
  const bar = useBarMenu();
  return (
    <span className="flex items-center gap-0.5" data-tablet-menus="">
      {MENUS.map((m, i) => (
        <Menu key={m}>
          <MenuTrigger>
            <Button
              variant="ghost"
              size={close ? "tight-sm" : "sm"}
              {...(i === 0 ? { "data-tablet-commands": "" } : {})}
              {...bar.button}
            >
              {m}
            </Button>
          </MenuTrigger>
          <MenuContent title={m} align="start" onCloseAutoFocus={bar.onCloseAutoFocus}>
            <PlacedItems placement="menubar" menu={m} />
          </MenuContent>
        </Menu>
      ))}
    </span>
  );
}

/** The bar's band for a toast (`b`: the bar's box): between its leading controls (the way back, menus) and trailing
 *  ones (links, palette, theme), never over a control; none where too narrow (the status bar's band takes it then). Each
 *  control's box counts whether the bar is back or slid up. */
function between(b: ToastBox | null, lead: HTMLElement | null, trail: HTMLElement | null): ToastBox | null {
  // the controls shown at each end (one a narrow window hides has no box)
  const shown = (cell: HTMLElement | null) =>
    [...(cell?.children ?? [])].map((e) => e.getBoundingClientRect()).filter((r) => r.width > 0);
  const first = shown(lead);
  const last = shown(trail);
  if (!b || first.length === 0 || last.length === 0) return b;
  const from = Math.max(...first.map((r) => r.right)) + 8 - b.left;
  const to = Math.min(...last.map((r) => r.left)) - 8 - b.left;
  return to - from >= 160 ? { ...b, left: b.left + from, width: to - from } : null;
}

/** The desktop's top bar while `phone` runs; `toggle`: the menu is a sheet, its toggle leading the bar, open while
 *  `shown`; `touch`: a tablet's (menus as sheets, no menu bar). */
export function PhoneTopBar({
  phone,
  toggle,
  shown,
  touch = false,
}: {
  phone: PhoneSession;
  toggle: boolean;
  shown: boolean;
  touch?: boolean;
}) {
  const lead = useRef<HTMLDivElement>(null);
  const trail = useRef<HTMLDivElement>(null);
  const cell = useRef<HTMLDivElement>(null);
  const shows = useNameRoom(lead, trail, cell);
  const hint = usePaletteHint();
  const settings = useBarMenu();
  // the toasts' band in the bar (`../stage/toastBands.ts`): where it stands, or would stand when back in the immersive
  // view
  const bar = useRef<HTMLElement>(null);
  const away = useGiveWay(bar, GIVE_WAY, toggle);
  // the menus nearer to each other, and the bar's three parts too
  const close = away >= 3;
  // a toast in that band: the name fades out meanwhile (still said to assistive technology)
  const toastOver = useToastOverBar();
  useToastBand("top", (rest) => {
    const e = bar.current;
    const b = rest
      ? e && e.offsetHeight > 0
        ? { left: 0, top: 0, width: e.offsetWidth, height: e.offsetHeight }
        : null
      : boxOf(e);
    return between(b, lead.current, trail.current);
  });
  return (
    // three columns, the name in the middle: centred in the window while the sides can be equally wide; where they
    // cannot, each keeps its own width and the name is cut first
    <TopBar
      ref={bar}
      giveWay={away}
      toastOver={toastOver}
      className={cn(
        "@container grid grid-cols-[minmax(max-content,1fr)_minmax(4rem,auto)_minmax(max-content,1fr)]",
        close ? "gap-2" : "gap-3",
      )}
    >
      <div ref={lead} className="flex min-w-0 items-center gap-1">
        {toggle ? <MenuToggle shown={shown} /> : null}
        <span className="mr-1.5">
          <Brand badgesAway={Math.max(0, away - 5)} />
        </span>
        <WayHome worded={away < 4} />
        <Separator orientation="vertical" length="short" className="mr-1 ml-0.5" />
        {touch ? <TouchMenus close={close} /> : <MenuBar close={close} />}
      </div>
      {/* the name gives way, the state's badge never: the cell is never narrower than the badges that stay and cuts what
          is wider (a name, *Switching off…* in the narrowest bars), the name's hit area standing above and below it */}
      <div
        ref={cell}
        className="flex min-w-0 items-center justify-center gap-1.5 overflow-x-clip transition-opacity duration-(--dur-fast) in-data-[toast-over]:opacity-0"
        data-phone-title=""
      >
        <Name phone={phone} shows={shows} />
      </div>
      <div ref={trail} className="flex min-w-0 shrink-0 items-center justify-end gap-1.5">
        {/* *Try other projects*' long words go first, under a 108 rem bar (the grid, 24 px narrower than the window:
            a window of about 1750 px): shown below that, they crowd the phone's state against Guide, push the name off
            the window's centre or out of the bar; then the others, each whole */}
        <ProjectLinks
          hidden={{
            emulators: "@max-[108rem]:hidden",
            site: "@max-7xl:hidden",
            source: "@max-7xl:hidden",
            credits: "@max-5xl:hidden",
            guide: "@max-4xl:hidden",
          }}
          shown={{ credits: away < 1, guide: away < 2 }}
          rule="hidden"
          after={away < GIVE_WAY ? "" : "@max-3xl:hidden"}
          privacy={away < GIVE_WAY}
        />
        <span className={cn("flex", away >= 5 && "hidden")}>
          <PaletteHint {...hint} from="7xl" />
        </span>
        <ThemeMenu bar={settings} />
      </div>
    </TopBar>
  );
}
