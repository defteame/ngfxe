// SPDX-License-Identifier: MPL-2.0
// The store's UI slice, spread into `./store.ts` beside the domain's: the page's chrome as the person left it (the
// running phone's menu, the command palette, the open dialog, the immersive view, the phone's bar hidden, the developer
// options and what they set, the dynamic stage's light, the skin editor's side panels), each kept in this browser where
// said. It reads of the rest only what it names (`UiNeeds`).
//
// **The menu** stands in one of two places, as the running phone's shell lays it out (`at`, set by `setMenuAt`): beside
// the stage as the panel, expanded or collapsed to its rail (kept, `panelOpen`), or as a sheet over the page on a
// narrower window or a phone's (`sheetOpen`, for this page's life only: a phone's window never starts under it, and
// opening it says nothing about the desktop's panel). `setMenu` shows the menu where it stands; the shell's own parts
// say which (`setPanel`, `setSheet`). The open section is shared by both; a phone powered on starts at Actions.

import type { Core, CoreInfo, Face } from "../core/types";
import { lightOf, lightValue, SATURATION_KEY, STRENGTH_KEY, type StageLight } from "../model/lights/stageLight";
import type { Prefs, SeenAt } from "../model/privacy/seen";
import type { Arrangement } from "../model/skin/closeUp";
import {
  DITHER_DEFAULT,
  DITHER_EXAGGERATION,
  ditherAmount,
  ditherOf,
  isDefaultDither,
  type Dither,
} from "../model/screen/ditherSettings";
import { runningFiles } from "./can";

export type DialogName =
  | "sms"
  | "mms"
  | "mms-sent"
  | "mail"
  | "mail-sent"
  | "sync"
  | "ota"
  | "call"
  | "editor"
  | "about"
  | "options"
  | "reset"
  | "sounds"
  | "kept"
  | "held"
  | "wave"
  | "credits"
  | "diagnostics"
  | "privacy"
  | "image-source"
  | "storage"
  | "guide"
  | "notices"
  | "emulators";

/** The running phone's menu's sections, top to bottom, at most one open (its header closes it): what is done and set
 *  first (Actions, the phone's own files where they can be read, Configuration, Keyboard, Snapshots), then what is read
 *  (Status, with the camera and the microphone; Logs). The last is the developer's, in the menu only while the developer
 *  options are shown (`menuSections`). */
export const MENU_SECTIONS = [
  "actions",
  "files",
  "config",
  "keyboard",
  "snapshots",
  "status",
  "logs",
  "developer",
] as const;
export type MenuSection = (typeof MENU_SECTIONS)[number];
/** Status's group of the camera and the microphone, which once was the Media section. */
export const MEDIA_GROUP = "media";
/** The developer's section: the menu's last, and only while *Show developer options* is on. */
export const DEVELOPER_SECTION: MenuSection = "developer";
/** The phone's own files: only for a phone whose files can be read (`./can.ts`'s `runningFiles`). */
export const FILES_SECTION: MenuSection = "files";

/** The sections the menu has (`../features/phone/menu/MenuPanel.tsx`'s headers, its rail's icons, the palette's
 *  commands): the developer's only while the developer options are shown, the phone's files only where they can be read
 *  (`files`); one the menu has not has no header, icon or command, and is not shown. */
export function menuSections(developer: boolean, files = true): readonly MenuSection[] {
  return MENU_SECTIONS.filter((s) => (developer || s !== DEVELOPER_SECTION) && (files || s !== FILES_SECTION));
}

/** The keys the menu's panel is kept under, per browser: its own (`expanded` or `collapsed`), and an older inspector's
 *  (`closed`: the rail), read where the panel's own is not kept. */
export const MENU_KEY = "ngfxe.menu";
export const INSPECTOR_KEY = "ngfxe.inspector";

/** Whether the menu's panel starts expanded: as kept (`MENU_KEY`), else as an older inspector was kept
 *  (`INSPECTOR_KEY`: closed means the rail), else expanded. */
export function menuOpenOf(kept: string | null, inspector: string | null): boolean {
  if (kept === "expanded" || kept === "collapsed") return kept === "expanded";
  return inspector !== "closed";
}

/** Where the menu stands: beside the stage (the panel and its rail), or a sheet over the page. */
export type MenuAt = "panel" | "sheet";

/** The running phone's menu. */
export interface MenuState {
  /** The panel expanded beside the stage (else its rail of icons), kept in this browser. */
  panelOpen: boolean;
  /** The sheet open over the page, for this page's life. */
  sheetOpen: boolean;
  /** The sheet went for the phone (`showPhone`): the keyboard goes to it, whatever opened the sheet. */
  toPhone: boolean;
  /** Where the menu stands now (the shell's). */
  at: MenuAt;
  /** The section open in it (none: all closed): Actions when a phone is powered on, then as chosen, a restart too. */
  section: MenuSection | null;
  /** How many times a section was asked for (the menu moves the keyboard's focus to that section's header). */
  asked: number;
  /** The group of the section asked for (scrolled to, its section open; null: the section's top). */
  group: string | null;
}

/** Whether the menu is shown where it stands: its panel expanded, or its sheet open. */
export function menuShown(m: Pick<MenuState, "at" | "panelOpen" | "sheetOpen">): boolean {
  return m.at === "panel" ? m.panelOpen : m.sheetOpen;
}

/** The key the immersive view is kept under, per browser: `on` or `off` (none: the device's default). */
export const IMMERSIVE_KEY = "ngfxe.immersive";

/** The key the navigation key's sliding is kept under, per browser: `off`, else on. */
export const NAV_SLIDE_KEY = "ngfxe.nav.slide";

/** The key the phones' arrangements close up are kept under, per browser: JSON, a phone's key to its arrangement. */
export const CLOSE_UP_KEY = "ngfxe.close-up";

/** The key that the turned page was explained is kept under, per browser. */
export const TURN_KEY = "ngfxe.close-up.turn";

const ARRANGEMENTS: readonly Arrangement[] = ["drawn", "photo", "whole", "upright"];

/** The kept arrangements; what cannot be read is none. */
export function arrangementsOf(kept: string | null | undefined): Readonly<Record<string, Arrangement>> {
  try {
    const all: unknown = JSON.parse(kept ?? "{}");
    if (typeof all !== "object" || all === null) return {};
    const known = Object.entries(all).filter((e): e is [string, Arrangement] =>
      ARRANGEMENTS.includes(e[1] as Arrangement),
    );
    return Object.fromEntries(known);
  } catch {
    return {};
  }
}

/** The key a phone's fast start is kept under, per browser: `on`, else off. */
export const FAST_START_KEY = "ngfxe.start.fast";

/** The keys the skin editor's side panels are kept under, per browser: `open` or `folded` (none: open). */
export const SKIN_PANEL_KEYS = { left: "ngfxe.skin-editor.checklist", right: "ngfxe.skin-editor.properties" } as const;

/** The keys the skin editor's panels' sizes are kept under, per browser: CSS pixels (none, or empty: the editor's
 *  own): the structure's width, the properties' width, and the height of the structure's skin part. */
export const SKIN_PANEL_SIZE_KEYS = {
  left: "ngfxe.skin-editor.structure-width",
  right: "ngfxe.skin-editor.properties-width",
  skin: "ngfxe.skin-editor.skin-part-height",
} as const;

/** A size kept under a key: a whole number of CSS pixels above 0, else none (the editor's own). */
function sizeOf(kept: string | null): number | null {
  const n = Number(kept);
  return kept !== null && kept !== "" && Number.isInteger(n) && n > 0 ? n : null;
}

/** The key the phone's bar is kept hidden or shown under, per browser: `collapsed` or `shown` (none: shown). */
export const BAR_KEY = "ngfxe.bar";

/** The keys the developer options and the dither are kept under, per browser. */
export const DEVELOPER_KEY = "ngfxe.developer";
export const DITHER_KIND_KEY = "ngfxe.dither.kind";
export const DITHER_AMOUNT_KEY = "ngfxe.dither.amount";

/** The dither the stage lays: the developer's while the developer options are shown, else the default (a setting no
 *  control shows does not apply). */
export function ditherInUse(s: Pick<UiState, "developer" | "dither">): Dither {
  return s.developer && !isDefaultDither(s.dither) ? s.dither : DITHER_DEFAULT;
}

/** How many times stronger the stage draws its dither: `DITHER_EXAGGERATION` while a developer asks (*Exaggerate ×20*,
 *  the options shown), else 1. */
export function ditherGainOf(s: Pick<UiState, "developer" | "ditherExaggerated">): number {
  return s.developer && s.ditherExaggerated ? DITHER_EXAGGERATION : 1;
}

/** Whether the stage shows the banding test strip: asked for, with the developer options shown. */
export function stripShown(s: Pick<UiState, "developer" | "bandingStrip">): boolean {
  return s.developer && s.bandingStrip;
}

/** The UI slice's fields. */
export interface UiState {
  /** The running phone's menu (`MenuState`). */
  menu: MenuState;
  /** The command palette is open (Ctrl K, ⌘K). */
  palette: boolean;
  dialog: DialogName | null;
  /** The running phone's immersive view (the bars away, the phone on the whole screen:
   *  `../features/phone/immersive.ts`) as the person set it in this browser; null: the device's default (on in an
   *  installed app on a phone, off elsewhere: `immersiveByDefault`). */
  immersive: boolean | null;
  /** The phone's bar on a phone's window hidden to its handle (`../features/phone/shell/PhoneControls.tsx`'s ⌄), kept
   *  in this browser. The immersive view hides it too, in its own way. */
  barCollapsed: boolean;
  /** How each phone held sideways is shown, by its key, where the person has chosen (`../model/skin/closeUp.ts`), kept
   *  in this browser. */
  arrangements: Readonly<Record<string, Arrangement>>;
  /** The arrangement a phone held sideways is shown in now; null: no such phone is shown. */
  arrangementShown: Arrangement | null;
  /** Its skin has a picture of its keyboard, for the arrangement on it. */
  keyboardPictured: boolean;
  /** The person was told, in this browser, that the page lies turned with a phone held sideways. */
  turnSeen: boolean;
  /** One finger, or the mouse, rocks a phone's navigation key without lifting (`../model/input/rock.ts`), kept per
   *  browser for every phone; on unless switched off. */
  navSlide: boolean;
  /** A phone starts as fast as the computer can while it makes no sound, then goes at its own speed; kept per browser
   *  for every phone; off unless switched on, and read as a phone starts. */
  fastStart: boolean;
  /** The skin editor's side panels (the checklist at its left, the properties at its right), open unless folded, kept
   *  per browser; the editor lays them out as its width allows (`../features/skin-editor/Panels.tsx`). */
  skinPanels: { readonly left: boolean; readonly right: boolean };
  /** The skin editor's panels' sizes as the person dragged their splitters, CSS pixels, kept per browser (null: the
   *  editor's own): the structure's and the properties' widths, and the structure's skin part's height. */
  skinPanelSizes: { readonly left: number | null; readonly right: number | null; readonly skin: number | null };
  /** The dynamic stage's light as the person set it (`../model/lights/stageLight.ts`): its strength and saturation,
   *  each a share of the default (1 unless set), kept per browser. */
  stageLight: StageLight;
  /** *Show developer options*: the menu has its last section, Developer, and what is set there applies; kept per
   *  browser (`ngfxe.developer`), off unless chosen. It guards nothing: it is for developing the emulator's look, and
   *  its parts are in the page either way. */
  developer: boolean;
  /** The stage's dither as a developer set it (`../model/screen/ditherSettings.ts`; the default unless set), kept per
   *  browser; it applies while the developer options are shown (`ditherInUse`). */
  dither: Dither;
  /** *Exaggerate ×20* (`../model/screen/ditherSettings.ts`'s `DITHER_EXAGGERATION`): the dither drawn twenty times
   *  stronger, for looking only. Never kept, off again when the developer options are hidden, in use while they are
   *  shown (`ditherGainOf`). */
  ditherExaggerated: boolean;
  /** *Banding test strip*: a ramp of the stage's own colours behind the phone, to watch the dither's bands. Never kept,
   *  off again when the developer options are hidden, shown while they are (`stripShown`). */
  bandingStrip: boolean;
  /** What the skin editor has open, and from which door: the Skins page or a running phone; null when it is closed. */
  editing: SkinEditing | null;
}

/** What the skin editor has open (`UiState.editing`): a package, a look of it and a view where given, the door it was
 *  opened from, and the draft it resumes, where it opened on one (a draft's *Resume*). */
export interface SkinEditing {
  package: string;
  skin?: string;
  view?: string;
  door: "library" | "phone";
  draft?: string;
}

/** The UI slice's fields and actions. */
export interface UiSlice extends UiState {
  /** Shows or hides the menu where it stands (`at`), at a section if given: that section opens, scrolled to its group
   *  `group` if given (`MEDIA_GROUP`: Status's camera and microphone). */
  setMenu(open: boolean, section?: MenuSection, group?: string): void;
  /** The menu's panel out of a wide phone's way (`on`), and back: only while nobody has said where it is to be, and
   *  not kept. */
  yieldPanel(on: boolean): void;
  /** Expands or collapses the menu's panel beside the stage (kept), at a section as `setMenu`. */
  setPanel(open: boolean, section?: MenuSection, group?: string): void;
  /** Opens or closes the menu's sheet over the page, at a section as `setMenu`. */
  setSheet(open: boolean, section?: MenuSection, group?: string): void;
  /** The phone in view with the keyboard, for what comes to it now: a menu that stands over the page goes. */
  showPhone(): void;
  /** Where the menu stands now (the running phone's shell says it); moving closes its sheet. */
  setMenuAt(at: MenuAt): void;
  /** A section's own header: opens it, closing the one open before, or closes it where it is open, leaving none open
   *  (kept). */
  toggleSection(section: MenuSection): void;
  setPalette(open: boolean): void;
  openDialog(d: DialogName): void;
  closeDialog(): void;
  /** The immersive view on or off, kept in this browser. */
  setImmersive(on: boolean): void;
  /** The phone's bar hidden to its handle, or shown, kept in this browser. */
  setBarCollapsed(on: boolean): void;
  /** A phone held sideways shown in this arrangement from now on, kept in this browser. */
  setArrangement(key: string, arrangement: Arrangement): void;
  /** What is shown now, and whether its keyboard has a picture. */
  setArrangementShown(arrangement: Arrangement | null, pictured?: boolean): void;
  noteTurnSeen(): void;
  /** Sliding on the navigation key on or off, kept in this browser. */
  setNavSlide(on: boolean): void;
  /** Phones start fast from now on, or not; a phone that runs is left as it is. */
  setFastStart(on: boolean): void;
  /** A side panel of the skin editor open in its column or folded to its rail, kept in this browser. */
  setSkinPanel(side: "left" | "right", open: boolean): void;
  /** A size of the skin editor's panels set by its splitter (null: the editor's own again), kept in this browser. */
  setSkinPanelSize(which: "left" | "right" | "skin", px: number | null): void;
  /** The dynamic stage's light changed (either value, within the sliders' range and on their steps) and kept. */
  setStageLight(patch: Partial<StageLight>): void;
  /** Shows or hides the developer options (kept); hiding them closes the developer's section if it is open. */
  setDeveloper(on: boolean): void;
  /** The dither's kind or amount changed and kept. */
  setDither(patch: Partial<Dither>): void;
  /** *Exaggerate ×20* on or off (never kept). */
  setDitherExaggerated(on: boolean): void;
  /** *Banding test strip* on or off (never kept). */
  setBandingStrip(on: boolean): void;
}

/** What the UI slice reads of the rest of the state: the running phone (an open dialog or palette takes the keyboard
 *  from it, and its files may be read or not), and the privacy notice's note (Privacy's dialog shows its words). */
export interface UiNeeds {
  readonly info: CoreInfo | null;
  readonly phone: { face: Pick<Face, "files" | "abilities"> } | null;
  notePrivacy(at: SeenAt): void;
}

/** The UI slice over the store's `set` and `get`, the core (`focusLost`) and the page's preferences. */
export function uiSlice(
  set: (patch: Partial<UiState>) => void,
  get: () => UiSlice & UiNeeds,
  core: Pick<Core, "focusLost">,
  prefs: Prefs,
): UiSlice {
  /** The menu shown or hidden at `where`, at a section the menu has (else as it was). */
  const show = (where: MenuAt, open: boolean, asked?: MenuSection, group?: string) => {
    const m = get().menu;
    const has = menuSections(get().developer, runningFiles(get()));
    const section = asked !== undefined && has.includes(asked) ? asked : undefined;
    if (where === "panel") prefs.set(MENU_KEY, open ? "expanded" : "collapsed");
    set({
      menu: {
        ...m,
        ...(where === "panel" ? { panelOpen: open } : { sheetOpen: open, toPhone: false }),
        section: section ?? m.section,
        asked: open && section !== undefined ? m.asked + 1 : m.asked,
        group: section !== undefined ? (group ?? null) : m.group,
      },
    });
  };
  const developer = prefs.get(DEVELOPER_KEY) === "on";
  return {
    menu: {
      panelOpen: menuOpenOf(prefs.get(MENU_KEY), prefs.get(INSPECTOR_KEY)),
      sheetOpen: false,
      toPhone: false,
      at: "panel",
      section: "actions",
      asked: 0,
      group: null,
    },
    palette: false,
    dialog: null,
    immersive: ({ on: true, off: false } as Record<string, boolean>)[prefs.get(IMMERSIVE_KEY) ?? ""] ?? null,
    barCollapsed: prefs.get(BAR_KEY) === "collapsed",
    arrangements: arrangementsOf(prefs.get(CLOSE_UP_KEY)),
    arrangementShown: null,
    keyboardPictured: false,
    turnSeen: prefs.get(TURN_KEY) !== null,
    navSlide: prefs.get(NAV_SLIDE_KEY) !== "off",
    fastStart: prefs.get(FAST_START_KEY) === "on",
    skinPanels: {
      left: prefs.get(SKIN_PANEL_KEYS.left) !== "folded",
      right: prefs.get(SKIN_PANEL_KEYS.right) !== "folded",
    },
    skinPanelSizes: {
      left: sizeOf(prefs.get(SKIN_PANEL_SIZE_KEYS.left)),
      right: sizeOf(prefs.get(SKIN_PANEL_SIZE_KEYS.right)),
      skin: sizeOf(prefs.get(SKIN_PANEL_SIZE_KEYS.skin)),
    },
    stageLight: lightOf(prefs.get(STRENGTH_KEY), prefs.get(SATURATION_KEY)),
    developer,
    dither: ditherOf(prefs.get(DITHER_KIND_KEY), prefs.get(DITHER_AMOUNT_KEY)),
    ditherExaggerated: false,
    bandingStrip: false,
    editing: null,

    yieldPanel(on) {
      if (prefs.get(MENU_KEY) !== null || prefs.get(INSPECTOR_KEY) !== null) return;
      if (get().menu.panelOpen === on) set({ menu: { ...get().menu, panelOpen: !on } });
    },
    setMenu(open, section, group) {
      show(get().menu.at, open, section, group);
    },

    setPanel(open, section, group) {
      show("panel", open, section, group);
    },

    setSheet(open, section, group) {
      show("sheet", open, section, group);
    },

    setMenuAt(at) {
      const m = get().menu;
      if (m.at !== at) set({ menu: { ...m, at, sheetOpen: false } });
    },

    toggleSection(section) {
      const m = get().menu;
      // a section the menu does not have (the developer's, its options hidden) is not opened
      if (!menuSections(get().developer, runningFiles(get())).includes(section)) return;
      set({ menu: { ...m, section: m.section === section ? null : section, group: null } });
    },

    showPhone() {
      const { menu } = get();
      if (menu.at === "sheet" && menu.sheetOpen) set({ menu: { ...menu, sheetOpen: false, toPhone: true } });
    },

    setPalette(open) {
      if (open && get().phone) core.focusLost();
      set({ palette: open });
    },

    openDialog(d) {
      if (get().phone) core.focusLost();
      // Privacy opened, the notice's words in it: the notice seen
      if (d === "privacy") get().notePrivacy("dialog");
      set({ dialog: d });
    },

    closeDialog() {
      set({ dialog: null });
    },

    setImmersive(on) {
      prefs.set(IMMERSIVE_KEY, on ? "on" : "off");
      set({ immersive: on });
    },

    setBarCollapsed(on) {
      prefs.set(BAR_KEY, on ? "collapsed" : "shown");
      set({ barCollapsed: on });
    },

    setArrangement(key, arrangement) {
      const arrangements = { ...get().arrangements, [key]: arrangement };
      prefs.set(CLOSE_UP_KEY, JSON.stringify(arrangements));
      set({ arrangements });
    },

    setArrangementShown(arrangement, pictured = false) {
      const { arrangementShown, keyboardPictured } = get();
      if (arrangementShown !== arrangement || keyboardPictured !== pictured)
        set({ arrangementShown: arrangement, keyboardPictured: pictured });
    },

    noteTurnSeen() {
      prefs.set(TURN_KEY, "seen");
      set({ turnSeen: true });
    },

    setNavSlide(on) {
      prefs.set(NAV_SLIDE_KEY, on ? "on" : "off");
      set({ navSlide: on });
    },

    setFastStart(on) {
      prefs.set(FAST_START_KEY, on ? "on" : "off");
      set({ fastStart: on });
    },

    setSkinPanel(side, open) {
      prefs.set(SKIN_PANEL_KEYS[side], open ? "open" : "folded");
      set({ skinPanels: { ...get().skinPanels, [side]: open } });
    },

    setSkinPanelSize(which, px) {
      const size = px === null ? null : sizeOf(String(Math.round(px)));
      if (get().skinPanelSizes[which] === size) return;
      prefs.set(SKIN_PANEL_SIZE_KEYS[which], size === null ? "" : String(size));
      set({ skinPanelSizes: { ...get().skinPanelSizes, [which]: size } });
    },

    setStageLight(patch) {
      const now = get().stageLight;
      const next: StageLight = {
        strength: lightValue(patch.strength ?? now.strength),
        saturation: lightValue(patch.saturation ?? now.saturation),
      };
      if (next.strength === now.strength && next.saturation === now.saturation) return;
      prefs.set(STRENGTH_KEY, String(Math.round(next.strength * 100)));
      prefs.set(SATURATION_KEY, String(Math.round(next.saturation * 100)));
      set({ stageLight: next });
    },

    setDeveloper(on) {
      prefs.set(DEVELOPER_KEY, on ? "on" : "off");
      const m = get().menu;
      // its section goes with it: if open, it closes, leaving none open, and the menu moves nowhere. Switching the
      // options on opens nothing, and what is only for looking goes off with them (shown again, it starts off)
      const looks = on ? {} : { ditherExaggerated: false, bandingStrip: false };
      if (!on && m.section === DEVELOPER_SECTION) set({ developer: on, menu: { ...m, section: null }, ...looks });
      else set({ developer: on, ...looks });
    },

    setDither(patch) {
      const now = get().dither;
      const next: Dither = { kind: patch.kind ?? now.kind, amount: ditherAmount(patch.amount ?? now.amount) };
      if (next.kind === now.kind && next.amount === now.amount) return;
      prefs.set(DITHER_KIND_KEY, next.kind);
      prefs.set(DITHER_AMOUNT_KEY, String(Math.round(next.amount * 100)));
      set({ dither: next });
    },

    setDitherExaggerated(on) {
      set({ ditherExaggerated: on });
    },

    setBandingStrip(on) {
      set({ bandingStrip: on });
    },
  };
}
