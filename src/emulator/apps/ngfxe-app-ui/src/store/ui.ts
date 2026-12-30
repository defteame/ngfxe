// SPDX-License-Identifier: MPL-2.0
// The store's UI slice, spread into `./store.ts` beside the domain's: the page's chrome as the person left it (the
// running phone's menu, the command palette, the open dialog, the full screen, the phone's bar hidden, the developer
// options and what they set, the dynamic stage's light, the skin editor's side panels), each kept in this browser where
// said. It reads of the rest only what it names (`UiNeeds`).
//
// **The menu** stands in one of two places, as the running phone's shell lays it out (`at`, set by `setMenuAt`): beside
// the stage as the panel, expanded or collapsed to its rail (kept, `panelOpen`), or as a sheet over the page on a
// narrower window or a phone's (`sheetOpen`, for this page's life only: a phone's window never starts under it, and
// opening it says nothing about the desktop's panel). Until a person has moved the panel, each phone starts with it as
// `startPanel` says: expanded where the phone is as large beside it. `setMenu` shows the menu where it stands; the shell's own parts
// say which (`setPanel`, `setSheet`). The open section is shared by both; a phone powered on starts at Actions.

import { USUAL, type Side } from "@ngfxe/ui-kit/frame";

import { host } from "../core/env";
import type { Core, CoreInfo, Face } from "../core/types";
import { lightOf, lightValue, SATURATION_KEY, STRENGTH_KEY, type StageLight } from "../model/lights/stageLight";
import type { Prefs, SeenAt } from "../model/privacy/seen";
import type { KeysAt } from "../model/skin/closeUp";
import { KEYS_AT, keptUnder, SHOWN_AS, type PageLies, type ShownAs } from "../model/skin/shownAs";
import { poseId } from "../model/skin/views";
import {
  DITHER_DEFAULT,
  DITHER_EXAGGERATION,
  ditherAmount,
  ditherOf,
  isDefaultDither,
  type Dither,
} from "../model/screen/ditherSettings";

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
 *  first (Actions, the phone's own files, Configuration, Keyboard, Snapshots), then what is read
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

/** The sections the menu has (`../features/phone/menu/MenuPanel.tsx`'s headers, its rail's icons, the palette's
 *  commands), the same for every phone: the developer's only while the developer options are shown; one the menu has not
 *  has no header, icon or command, and is not shown. */
export function menuSections(developer: boolean): readonly MenuSection[] {
  return MENU_SECTIONS.filter((s) => developer || s !== DEVELOPER_SECTION);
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

/** The key *Full screen* is kept under, per browser: `on` or `off`. */
export const IMMERSIVE_KEY = "ngfxe.immersive";

/** The key the navigation key's sliding is kept under, per browser: `off`, else on. */
export const NAV_SLIDE_KEY = "ngfxe.nav.slide";

/** The key the ways the phones are shown are kept under, per browser: JSON, a phone's key to its poses' ids to the way
 *  it is shown there. */
export const SHOWN_AS_KEY = "ngfxe.shown-as";

/** The key the places of a phone's keys round its large display are kept under, per browser: JSON, a phone's key to its
 *  poses' ids to beside it or below (`../model/skin/closeUp.ts`'s `KeysAt`). */
export const KEYS_AT_KEY = "ngfxe.keys-at";

/** The key the phones whose page is kept upright are kept under, per browser: JSON, a phone's key to `true`. */
export const UPRIGHT_KEY = "ngfxe.upright";

/** The key the phones whose command keys have the display's words are kept under, per browser: JSON, their keys to
 *  `true`. */
export const COMMAND_WORDS_KEY = "ngfxe.command-words";

/** The key the page's turn is kept under, per browser: JSON (`PageTurn`). */
export const PAGE_TURN_KEY = "ngfxe.page-turn";

/** How the person holds the device with a phone on its side in it, the same for every phone: how they hold their own is
 *  no trait of the phone on the page. */
export interface PageTurn {
  /** The side the phone lay on last, by the device's sensor or the person's word. */
  readonly side: Side;
  /** It goes by how the device is held; null: nobody has said, so it does where its sensor tells without a question. */
  readonly sensor: boolean | null;
  /** How often the person has turned the page round: 0, it stands; 1, it lies with the phone; 2, on the other side.
   *  Never kept: a page opened again knows nothing of the hand. */
  readonly times: 0 | 1 | 2;
}

/** The page's turn as kept; what cannot be read is the usual one. */
export function pageTurnOf(kept: string | null | undefined): PageTurn {
  let said: { side?: unknown; sensor?: unknown } = {};
  try {
    said = (JSON.parse(kept ?? "") as typeof said | null) ?? {};
  } catch {
    // none kept, or not readable
  }
  return {
    side: said.side === -90 ? -90 : USUAL,
    sensor: typeof said.sensor === "boolean" ? said.sensor : null,
    times: 0,
  };
}

/** The key the phones whose pen a finger aims first are kept under, per browser: JSON, the list of their keys. */
export const PRECISE_PEN_KEY = "ngfxe.pen.precise";

/** The kept phones; what cannot be read is none. */
export function precisePensOf(kept: string | null | undefined): ReadonlySet<string> {
  try {
    const all: unknown = JSON.parse(kept ?? "[]");
    return new Set(Array.isArray(all) ? all.filter((k): k is string => typeof k === "string") : []);
  } catch {
    return new Set();
  }
}

/** The key the controls a person has used are kept under, per browser: JSON, a control's id to `true`. */
export const USED_KEY = "ngfxe.used";

/** The entries of a kept JSON object, each as `read` has it; one it cannot read is left out, and a text that is no
 *  object has none. */
function keptBy<T>(kept: string | null | undefined, read: (value: unknown) => T | null): Readonly<Record<string, T>> {
  try {
    return entriesBy(JSON.parse(kept ?? "{}"), read);
  } catch {
    return {};
  }
}

function entriesBy<T>(all: unknown, read: (value: unknown) => T | null): Readonly<Record<string, T>> {
  if (typeof all !== "object" || all === null) return {};
  return Object.fromEntries(
    Object.entries(all).flatMap(([key, value]) => {
      const known = read(value);
      return known === null ? [] : [[key, known]];
    }),
  );
}

/** Each phone's choices of how it is shown, by its key and its pose's id, apart for a page on its side (`keptUnder`). */
export type ShownAsKept = Readonly<Record<string, Readonly<Record<string, ShownAs>>>>;
/** The same of where its keys are round a large display. */
export type KeysAtKept = Readonly<Record<string, Readonly<Record<string, KeysAt>>>>;

/** What is kept of each phone in each of its poses, of the words that `all` has; what cannot be read is none. */
function posesOf<T extends string>(kept: string | null | undefined, all: Readonly<Record<T, unknown>>) {
  return keptBy(kept, (poses) => {
    const known = entriesBy(poses, (v) => (typeof v === "string" && Object.hasOwn(all, v) ? (v as T) : null));
    return Object.keys(known).length > 0 ? known : null;
  });
}

/** The kept ways the phones are shown, and where their keys are round a large display. */
export const shownAsOf = (kept: string | null | undefined): ShownAsKept => posesOf<ShownAs>(kept, SHOWN_AS);
export const keysAtOf = (kept: string | null | undefined): KeysAtKept => posesOf<KeysAt>(kept, KEYS_AT);

/** What is kept as said, by its key: the phones whose page is kept upright, the controls that were used; what cannot be
 *  read is none. */
export const saidOf = (kept: string | null | undefined): Readonly<Record<string, true>> =>
  keptBy(kept, (v) => (v === true ? true : null));

/** The same with `key` said, or no more. */
function saidAnew(before: Readonly<Record<string, true>>, key: string, on: boolean): Readonly<Record<string, true>> {
  const { [key]: _, ...others } = before;
  return on ? { ...others, [key]: true } : others;
}

/** The key a phone's fast start is kept under, per browser: `on` or `off`; none before a person chose. */
export const FAST_START_KEY = "ngfxe.start.fast";

/** The choice kept there, or null. */
const fastStartOf = (kept: string | null): boolean | null => (kept === "on" ? true : kept === "off" ? false : null);

/** Whether a phone with these `abilities` starts fast (the core's `FaceAbilities::starts_fast`): as the person `chose`,
 *  else where its start takes a minute and longer. One not known yet starts as most do. */
export function startsFast(
  chose: boolean | null,
  abilities: Pick<Face["abilities"], "long_start_s"> | undefined,
): boolean {
  return chose ?? (abilities?.long_start_s ?? null) !== null;
}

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
  /** *Full screen* as the person set it on a window that is no phone's, and on any in the Android app, kept in this
   *  browser (`../features/phone/immersive.ts`). */
  immersive: boolean;
  /** The side of the page that is the device's foot while a phone held on its side lies so with the page on a phone's
   *  window; null: nothing lies so. Never kept. */
  lying: "left" | "right" | null;
  /** What the bars' arrow said in the full screen, or since the device was turned; null: nothing yet. Never kept. */
  barsSaid: boolean | null;
  /** The bar of a phone's window hidden to its arrow (`../features/phone/shell/BarCorner.tsx`), kept in this browser. */
  barCollapsed: boolean;
  /** How each phone is shown in each of its poses where the person has chosen (`../model/skin/shownAs.ts`), kept in
   *  this browser. */
  shownAs: ShownAsKept;
  /** Where the keys of a phone without a keyboard are round its large display, in each of its poses where the person has
   *  chosen, kept in this browser. */
  keysAt: KeysAtKept;
  /** How the phone on the page is shown now; null: it has one way alone, or there is no phone. */
  shownNow: ShownAs | null;
  /** How the page lies under it, which a choice of the way is kept for. */
  shownOn: PageLies;
  /** The phones the person keeps the page upright for on a phone's window, whatever the pose, kept in this browser. */
  upright: Readonly<Record<string, true>>;
  /** The phones whose command keys, drawn on an upright page, have the words of their display, not names of their own,
   *  kept in this browser; none unless chosen. */
  commandWords: Readonly<Record<string, true>>;
  /** How the page lies with a phone held sideways, kept in this browser. */
  pageTurn: PageTurn;
  /** The phones, by their keys, on whose display a finger aims before the pen touches (`../model/input/aim.ts`), kept
   *  in this browser; none unless chosen. */
  precisePens: ReadonlySet<string>;
  /** The controls the person has used in this browser, of those a bar points at until then
   *  (`../features/phone/registry/stage.tsx`'s `told`). */
  used: Readonly<Record<string, true>>;
  /** One finger, or the mouse, rocks a phone's navigation key without lifting (`../model/input/rock.ts`), kept per
   *  browser for every phone; on unless switched off. */
  navSlide: boolean;
  /** A phone starts as fast as the computer can while it makes no sound, then goes at its own speed, or not; kept per
   *  browser for every phone, and read as a phone starts. Null: nobody chose, and each phone starts as its face says
   *  (`startsFast`). */
  fastStart: boolean | null;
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
  /** The menu's panel folded for a computer's full screen (`on`), and as it was after it: not kept. */
  foldPanel(on: boolean): void;
  /** The panel as a phone starts, expanded or its rail: nothing where a person has said how it stands, and not kept. */
  startPanel(open: boolean): void;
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
  /** Full screen on or off, kept in this browser; it begins with the bars hidden. */
  setImmersive(on: boolean): void;
  /** A phone held on its side lies so with the page, the device's foot at that side, or no longer (null). The bars are
   *  hidden anew at each turn. */
  setLying(side: "left" | "right" | null): void;
  /** The bars shown or hidden by their arrow: kept in this browser, or for as long as the page is as it is. */
  sayBars(shown: boolean, kept: boolean): void;
  /** The phone on the page shown this way in its pose from now on, as the page lies now (else `on`), kept in this
   *  browser. */
  showAs(shown: ShownAs, on?: PageLies): void;
  /** The keys of the phone on the page beside its large display from now on or below it, in its pose and for a page that
   *  lies as this one, kept in this browser. */
  putKeys(at: KeysAt): void;
  /** What is shown now, and how the page lies under it. */
  noteShown(shown: ShownAs | null, on?: PageLies): void;
  /** The page upright under the phone on it, or turned with it, kept in this browser. */
  setUpright(on: boolean): void;
  /** The display's words on the command keys of the phone on the page, or their names, kept in this browser. */
  setCommandWords(on: boolean): void;
  setPageTurn(part: Partial<PageTurn>): void;
  /** On this phone a finger aims first from now on, or touches at once, kept in this browser. */
  setPrecisePen(key: string, on: boolean): void;
  /** The control `id` was used, by whatever way, kept in this browser. */
  noteUsed(id: string): void;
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
  readonly phone: { key: string; face: Pick<Face, "files" | "abilities" | "poses">; pose?: number | undefined } | null;
  notePrivacy(at: SeenAt): void;
}

/** The UI slice over the store's `set` and `get`, the core (`focusLost`) and the page's preferences. */
export function uiSlice(
  set: (patch: Partial<UiState>) => void,
  get: () => UiSlice & UiNeeds,
  core: Pick<Core, "focusLost">,
  prefs: Prefs,
): UiSlice {
  // the panel folded for full screen, and nobody has moved it since
  let folded = false;
  /** The menu shown or hidden at `where`, at a section the menu has (else as it was). */
  const show = (where: MenuAt, open: boolean, asked?: MenuSection, group?: string) => {
    const m = get().menu;
    const has = menuSections(get().developer);
    const section = asked !== undefined && has.includes(asked) ? asked : undefined;
    if (where === "panel") {
      prefs.set(MENU_KEY, open ? "expanded" : "collapsed");
      folded = false;
    }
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
    // on from the start in the Android app, whose window has Android's bars to take away
    immersive: (prefs.get(IMMERSIVE_KEY) ?? (host() === "android" ? "on" : "off")) === "on",
    lying: null,
    barsSaid: null,
    barCollapsed: prefs.get(BAR_KEY) === "collapsed",
    shownAs: shownAsOf(prefs.get(SHOWN_AS_KEY)),
    keysAt: keysAtOf(prefs.get(KEYS_AT_KEY)),
    shownNow: null,
    shownOn: null,
    upright: saidOf(prefs.get(UPRIGHT_KEY)),
    commandWords: saidOf(prefs.get(COMMAND_WORDS_KEY)),
    pageTurn: pageTurnOf(prefs.get(PAGE_TURN_KEY)),
    precisePens: precisePensOf(prefs.get(PRECISE_PEN_KEY)),
    used: saidOf(prefs.get(USED_KEY)),
    navSlide: prefs.get(NAV_SLIDE_KEY) !== "off",
    fastStart: fastStartOf(prefs.get(FAST_START_KEY)),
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

    foldPanel(on) {
      const { menu } = get();
      const was = folded;
      folded = on && menu.panelOpen;
      if (folded || (!on && was)) set({ menu: { ...menu, panelOpen: !on } });
    },
    startPanel(open) {
      const { menu } = get();
      if (prefs.get(MENU_KEY) !== null || prefs.get(INSPECTOR_KEY) !== null || menu.panelOpen === open) return;
      set({ menu: { ...menu, panelOpen: open } });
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
      if (!menuSections(get().developer).includes(section)) return;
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
      // the browser leaving its full screen under a phone held on its side leaves the bars as they are
      set(on || get().lying === null ? { immersive: on, barsSaid: null } : { immersive: on });
    },

    setLying(side) {
      if (side !== get().lying) set({ lying: side, barsSaid: null });
    },

    sayBars(shown, kept) {
      if (!kept) {
        set({ barsSaid: shown });
        return;
      }
      prefs.set(BAR_KEY, shown ? "shown" : "collapsed");
      set({ barCollapsed: !shown });
    },

    showAs(shown, on = get().shownOn) {
      const { phone, shownAs: before } = get();
      if (phone === null) return;
      const shownAs = { ...before, [phone.key]: { ...before[phone.key], [keptUnder(poseId(phone), on)]: shown } };
      prefs.set(SHOWN_AS_KEY, JSON.stringify(shownAs));
      set({ shownAs });
    },

    putKeys(at) {
      const { phone, keysAt: before, shownOn } = get();
      if (phone === null) return;
      const keysAt = { ...before, [phone.key]: { ...before[phone.key], [keptUnder(poseId(phone), shownOn)]: at } };
      prefs.set(KEYS_AT_KEY, JSON.stringify(keysAt));
      set({ keysAt });
    },

    noteShown(shown, on = null) {
      const s = get();
      if (s.shownNow !== shown || s.shownOn !== on) set({ shownNow: shown, shownOn: on });
    },

    setUpright(on) {
      const { phone, upright: before } = get();
      if (phone === null) return;
      const upright = saidAnew(before, phone.key, on);
      prefs.set(UPRIGHT_KEY, JSON.stringify(upright));
      set({ upright });
    },

    setCommandWords(on) {
      const { phone, commandWords: before } = get();
      if (phone === null) return;
      const commandWords = saidAnew(before, phone.key, on);
      prefs.set(COMMAND_WORDS_KEY, JSON.stringify(commandWords));
      set({ commandWords });
    },

    setPageTurn(part) {
      const pageTurn = { ...get().pageTurn, ...part };
      const { side, sensor } = pageTurn;
      prefs.set(PAGE_TURN_KEY, JSON.stringify({ side, sensor }));
      set({ pageTurn });
    },

    setPrecisePen(key, on) {
      const precisePens = new Set(get().precisePens);
      if (on) precisePens.add(key);
      else precisePens.delete(key);
      prefs.set(PRECISE_PEN_KEY, JSON.stringify([...precisePens]));
      set({ precisePens });
    },

    noteUsed(id) {
      if (get().used[id] === true) return;
      const used = { ...get().used, [id]: true as const };
      prefs.set(USED_KEY, JSON.stringify(used));
      set({ used });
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
