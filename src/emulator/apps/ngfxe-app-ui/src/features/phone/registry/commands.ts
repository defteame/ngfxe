// SPDX-License-Identifier: MPL-2.0
// The running phone's commands, one registration each (`docs/architecture/ui.md#how-to-add`), and where they are placed
// (VS Code's model: commands, their placements as data). A registration is a group of commands that stand together (the
// power key's two, the network's messages and calls, the speed's choice): each one's words, icon, shortcut as the core
// reports it, whether it is offered and enabled, and what it does. The placements:
// - `menubar`: the desktop's top bar menus (Phone, Emulator, View, Help: `../menu/MenuBar.tsx`), a registration per
//   block; a choice is radio items, a tick a check item, `sub` a submenu (on a narrow window inline, no shortcut
//   shown);
// - `palette`: the command palette (`../../../app/CommandPalette.tsx`), under its menu's name, each item's words
//   standing alone (`title`, else label and words);
// - `view`: the phone's View sheet (the ways it is shown, full screen, size, look and views);
// - `appearance`: the View sheet's Appearance group (a phone's window has no Settings menu): the theme, accent and stage
//   (`../../theme`'s `appearanceIn`);
// - `stage`: the desktop stage cluster's View menu (`view` without the size, plus the stage and its light);
// - `more`: the phone menu sheet's ⋯ (what the desktop's top bar has that the sections have not: Help, the palette, the
//   project's links).
//
// `itemsFor(placement, ctx)` is pure, so placements are tested as a matrix (`./commands.test.ts`); views read it
// through `useItems`. Every item is an existing store action, so a placement adds no behaviour. What the running phone
// can never use (its face's `abilities`) is left out; what it cannot use now is greyed and says why.

import {
  CameraIcon,
  CircleHelpIcon,
  CloudDownloadIcon,
  CodeXmlIcon,
  CrosshairIcon,
  DownloadIcon,
  FilePlusIcon,
  FolderDownIcon,
  FolderIcon,
  FolderSearchIcon,
  GlobeIcon,
  HeadsetIcon,
  HistoryIcon,
  ImageIcon,
  KeyboardIcon,
  LayersIcon,
  MailIcon,
  MapIcon,
  Maximize2Icon,
  MessageSquareIcon,
  MicIcon,
  Minimize2Icon,
  MinusIcon,
  MonitorIcon,
  PackagePlusIcon,
  PaletteIcon,
  PanelLeftIcon,
  PanelRightIcon,
  PauseIcon,
  PhoneIcon,
  PhoneOffIcon,
  PlayIcon,
  PlugIcon,
  PlusIcon,
  PowerIcon,
  RadioIcon,
  RefreshCwIcon,
  RotateCwSquareIcon,
  RulerIcon,
  SaveIcon,
  ScanIcon,
  ScrollTextIcon,
  SearchIcon,
  SendIcon,
  SettingsIcon,
  SlidersHorizontalIcon,
  SmartphoneIcon,
  UploadIcon,
  UsersIcon,
  VoteIcon,
  WavesIcon,
  WifiIcon,
  ZapIcon,
} from "lucide-react";
import { queueWords } from "../../../model/content/came";
import { GUIDE_KEYWORDS, GUIDE_TITLE } from "../../../model/guide/quickGuide";
import { PRIVACY_TITLE } from "../../../model/privacy/notice";
import { ANDROID_DOWNLOAD, PHONE_VOTE, REPOSITORY, ROADMAP_URL } from "@ngfxe/brand/project";
import { isEarly } from "../../../model/library/families";
import { ANDROID_WORDS } from "../../../model/pwa/offer";
import { EMULATORS_WORDS } from "../../../model/emulators/words";
import { CREDITS_TITLE } from "../../../model/credits/words";
import { ROADMAP_WORDS, VOTE_WORDS } from "../../../model/vote/words";
import {
  createCommandService,
  itemsFor as kitItemsFor,
  titleOf,
  type Item as KitItem,
  type Placed as KitPlaced,
  type Registration as KitRegistration,
  type Scope,
} from "@ngfxe/ui-kit/registry";
import { StopIcon } from "@ngfxe/ui-kit/components/stop-icon";
import { frameNow, heldLies } from "@ngfxe/ui-kit/frame";
import { gravityAsks } from "@ngfxe/ui-kit/gravity";
import { followPhone, turnRound } from "../closeup/turnActs";
import { FOLLOW, roundWords } from "../closeup/turnWords";
import type { PhoneCommand, WindowCommand } from "../../../core/types";
import { hasMail, MAIL_IN, MAIL_NONE, mailSentWords } from "../../../model/messages/mail";
import { hasSync, SYNC } from "../../../model/messages/sync";
import { MMS_IN, MMS_NONE, sentWords } from "../../../model/messages/mms";
import { OTA_OFFER } from "../../../model/messages/ota";
import { ADD_FILES, CARD_TITLE, EXPORT_ALL, EXPORT_INSTANCE, FILES_TITLE } from "../../../model/files/words";
import { MemoryCardIcon } from "../../../shared/picture/cardIcon";
import { LidIcon } from "../LidIcon";
import { SEND as SEND_SETTINGS, settingsOffered, type SettingsKind } from "../../../model/options/internet";
import { mediaTitle } from "../../../model/options/mediaLive";
import { BLUETOOTH_HEADSET, POP_PORT_NONE, headsetWords, popPortChoices } from "../../../model/options/connectorWords";
import { buttonIn, pinIn, popPortNow } from "../../../model/options/plugs";
import { hangUps } from "../../../model/status/calls";
import { plugState } from "../../../model/status/status";
import { phonesKeys, shortcutOf, shortcutsShown } from "../../../model/input/shortcuts";
import { lookName, lookOf, lookTitle, lookValue } from "../../../model/skin/looks";
import { powerActs, powerWaits } from "../../../model/skin/power";
import { hasWays, isLarge, STANDS_ONLY, WAYS, waysOf, type WayNow } from "../../../model/skin/shownAs";
import { fitTimes, isLeast, realNear, shownTimes, sizeWords, mostOf } from "../../../model/skin/size";
import {
  MOVE_KEY,
  moveFirst,
  nextMove,
  offeredSkins,
  only,
  posesListed,
  showingWords,
  ticked,
  viewsOf,
} from "../../../model/skin/views";
import { SPEED } from "../../../model/status/meterWords";
import { notYet } from "../../../model/library/models";
import {
  addsByCard,
  hostCan,
  installsByCard,
  runningEarly,
  runningFiles,
  runningInstalls,
  takesContent,
} from "../../../store/can";
import { canDo, canPick } from "../../../store/context";
import { cardOf } from "../../../store/phones";
import { MEDIA_GROUP, menuShown, type AppState, type PhoneSession } from "../../../store/store";
import { WINDOW_COMMANDS } from "../../../store/windowCommands";
import { appearanceIn } from "../../theme";
import { setImmersiveFrom } from "../immersive";
import { showStageControls } from "../stage/StageControls";
import { sectionsShown, sheetPages } from "./sections";

/** Where a command is placed, in order. */
export const PLACEMENTS = ["menubar", "palette", "view", "appearance", "stage", "more"] as const;
export type Placement = (typeof PLACEMENTS)[number];

/** The desktop's top bar menus in order: a registration's menu, and its heading in the palette. */
export const MENUS = ["Phone", "Emulator", "View", "Help"] as const;

export type Menu = (typeof MENUS)[number];

/** What the commands read: the app's state and actions, whether the full screen is on (null: there is none to have),
 *  whether the menus are a narrow window's (no submenu), whether they are drawn flat otherwise (`flat`: a tablet's
 *  menus, the kit's menu, no submenu either), and where the project's links go (null: the desktop app, which has neither
 *  the site nor the source; the vote and the roadmap it has; `android`: a browser on Android, which the Android app is
 *  offered in). */
export interface Ctx {
  s: AppState;
  full: boolean | null;
  narrow: boolean;
  /** The page's own pointer is a finger. */
  finger?: boolean;
  flat?: boolean;
  links: { site: string | null; android?: boolean } | null;
}

/** Whether the menus have no submenus: a narrow window's, or drawn flat (a tablet's). */
const noSubmenus = (ctx: Ctx) => ctx.narrow || ctx.flat === true;

/** The running phone's Pop-Port, with its choices and the one in force; null where the face has none. */
function popPortOf(p: PhoneSession): { choices: { value: string; label: string }[]; now: string } | null {
  const port = p.face.connectors.find((c) => c.kind === "pop-port");
  if (port === undefined || port.options.length === 0) return null;
  return { choices: popPortChoices(port.options), now: p.popPortNext?.accessory ?? popPortNow(p.face, p.status) };
}

/** What the finger that aims first is called wherever it is switched on. */
export const PRECISE_PEN = "Precise pen";

/** What the display's words on the keys drawn for them are called. */
export const COMMAND_WORDS = "Words on command keys";

/** A command as a placement shows it now. */
export type Item = KitItem<Placement>;
export type Registration = KitRegistration<Ctx, Placement, Menu>;
export type Placed = KitPlaced<Placement, Menu>;

/** A running phone's registration: its items read the phone; none offered while no phone runs. */
type PhoneRegistration = Omit<Registration, "items"> & {
  items: (ctx: Ctx, phone: PhoneSession) => readonly Item[];
};

function onPhone(r: PhoneRegistration): Registration {
  return { ...r, items: (ctx) => (ctx.s.phone === null ? [] : r.items(ctx, ctx.s.phone)) };
}

/** A window command's first shortcut, for people (none that is the phone's now). */
const sc = (ctx: Ctx, c: WindowCommand) => shortcutOf(shortcutsShown(ctx.s.shortcuts, phonesKeys(ctx.s)), c);
const run = (ctx: Ctx, c: WindowCommand) => () => {
  ctx.s.runCommand(c);
};
const send = (ctx: Ctx, c: PhoneCommand) => () => {
  ctx.s.phoneCommand(c);
};

const SETTINGS_ICONS: Record<SettingsKind, NonNullable<KitItem["icon"]>> = {
  internet: WifiIcon,
  mms: ImageIcon,
  ptt: RadioIcon,
  mail: MailIcon,
  sync: RefreshCwIcon,
  all: LayersIcon,
};

/** The full screen's words, one for every phone. */
export const FULL_SCREEN = { words: "Full screen", leave: "Leave full screen" } as const;

/** An item greyed for a reason, where there is one. */
const greyed = (waits: string | null) => (waits === null ? {} : { disabled: true, hint: waits });

/** What the large display takes from a phone for as long as it is shown: the whole phone's looks and views. */
const WHOLE_ONLY = "Whole phone only";
const inLarge = (ctx: Ctx, why: string) => greyed(isLarge(ctx.s.shownNow) ? why : null);

/** Why a phone's views can't be chosen now, null where they can; undefined for a phone with one in every position. */
function viewsWait(ctx: Ctx, p: PhoneSession): string | null | undefined {
  const { presenter, views } = viewsOf(p);
  if (views.length > 1) return isLarge(ctx.s.shownNow) ? WHOLE_ONLY : null;
  return p.face.poses.some((_, pose) => presenter.views(pose).length > 1) ? moveFirst(p) : undefined;
}

/** How a phone's window lies; null in another. */
function windowLies(ctx: Ctx): "stands" | "lies" | null {
  if (!ctx.narrow) return null;
  // a page that turned itself lies in a window that stands
  const { turn, width, height } = frameNow();
  return turn !== 0 || height > width ? "stands" : "lies";
}

/** The ways the phone is shown, as they stand now. */
const waysNow = (ctx: Ctx, p: PhoneSession): readonly WayNow[] =>
  waysOf(p, {
    shown: ctx.s.shownNow,
    upright: ctx.s.upright[p.key] === true,
    window: windowLies(ctx),
  });

/** Whether the page turns by how the device is held: not before its system was asked, where it asks. */
const followed = (s: Ctx["s"]): boolean => s.pageTurn.sensor !== false && !gravityAsks();

/** Why the page has nothing to turn to now: the phone doesn't lie on its side in the window. */
function turnWaits(ctx: Ctx, p: PhoneSession): string | null {
  if (heldLies()) return null;
  const ways = waysNow(ctx, p);
  const large = ways.find((w) => w.id === "large")?.waits ?? null;
  if (large !== null) return large;
  if (windowLies(ctx) === "lies") return STANDS_ONLY;
  return ways.some((w) => w.id === "upright" && w.on) ? `${WAYS.upright} is on` : "Not in this position";
}

/** Why a phone's command keys have no word of their own to choose now: only a page that stands draws them; elsewhere
 *  the word on the display is the key. */
function commandsWait(ctx: Ctx, p: PhoneSession): string | null {
  const lid = waysNow(ctx, p).find((w) => w.id === "large")?.waits ?? null;
  if (lid !== null) return lid;
  if (windowLies(ctx) === "lies") return STANDS_ONLY;
  return isLarge(ctx.s.shownNow) && frameNow().turn === 0 ? null : `${WAYS.upright} only`;
}

/** The running phone's registrations, in menu order. */
const PHONE: readonly PhoneRegistration[] = [
  // — Phone —
  {
    id: "power",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx, p) => {
      // greyed, and why on a hover, in a position where the phone leaves the key unanswered
      const wait = powerWaits(p);
      const waits = wait === null ? {} : { disabled: true, hint: wait };
      return powerActs(p).map(({ id, words }) => ({
        id,
        words,
        icon: PowerIcon,
        keywords: ["off", "on", "power", "switch"],
        ...waits,
        ...(id === "power"
          ? { shortcut: sc(ctx, "power"), run: run(ctx, "power") }
          : { run: send(ctx, { cmd: "power_tap" }) }),
      }));
    },
  },
  {
    // a phone that opens: its next position, as the button in the bar takes it (`../shell/PoseSwitch.tsx`)
    id: "move",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx, p) => {
      const move = nextMove(p);
      if (move === null) return [];
      return [
        {
          id: "move",
          words: move.title,
          icon: LidIcon,
          shortcut: MOVE_KEY,
          keywords: ["pose", "open", "close", "lid", "fold", "flip"],
          run: () => {
            ctx.s.setPose(move.to);
          },
        },
      ];
    },
  },
  {
    id: "network",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx, p) => {
      const sent = ctx.s.mmsSent.length;
      const mailed = ctx.s.mailSent.length;
      const { multimedia, java } = p.face.abilities;
      return [
        {
          id: "sms",
          words: "Incoming message…",
          icon: MessageSquareIcon,
          keywords: ["text message", "sms", "text"],
          shortcut: sc(ctx, "sms"),
          run: run(ctx, "sms"),
        },
        // the operator's multimedia messages: one to the phone, and those the phone sent
        ...(multimedia
          ? [
              {
                id: "mms",
                words: MMS_IN,
                icon: ImageIcon,
                keywords: ["mms", "picture", "multimedia"],
                run: () => {
                  ctx.s.openDialog("mms");
                },
              },
              {
                id: "mms-sent",
                words: sentWords(sent),
                icon: SendIcon,
                keywords: ["mms", "sent", "multimedia"],
                disabled: sent === 0,
                hint: sent === 0 ? MMS_NONE : undefined,
                run: () => {
                  ctx.s.openDialog("mms-sent");
                },
              },
            ]
          : []),
        // e-mail at the operator's mail service: one into the phone's mailbox, and those the phone sent
        ...(hasMail(p.face)
          ? [
              {
                id: "mail",
                words: MAIL_IN,
                icon: MailIcon,
                keywords: ["email", "e-mail", "mail", "mailbox"],
                run: () => {
                  ctx.s.openDialog("mail");
                },
              },
              {
                id: "mail-sent",
                words: mailSentWords(mailed),
                icon: SendIcon,
                keywords: ["email", "e-mail", "mail", "sent"],
                disabled: mailed === 0,
                hint: mailed === 0 ? MAIL_NONE : undefined,
                run: () => {
                  ctx.s.openDialog("mail-sent");
                },
              },
            ]
          : []),
        // the operator's Sync service: what it keeps, files added to it, and how the phone's synchronisation went
        ...(hasSync(p.face)
          ? [
              {
                id: "sync",
                words: SYNC,
                icon: RefreshCwIcon,
                keywords: ["sync", "synchronise", "synchronize", "contacts", "calendar", "syncml"],
                run: () => {
                  ctx.s.openDialog("sync");
                },
              },
            ]
          : []),
        // a Java app offered over the air on the operator's server
        ...(java
          ? [
              {
                id: "ota",
                words: OTA_OFFER,
                icon: CloudDownloadIcon,
                keywords: ["ota", "java", "jad", "jar", "midlet", "install", "over the air"],
                run: () => {
                  ctx.s.openDialog("ota");
                },
              },
            ]
          : []),
        {
          id: "call",
          words: "Incoming call…",
          icon: PhoneIcon,
          shortcut: sc(ctx, "call"),
          run: run(ctx, "call"),
        },
        // one for each call, by its far end's number
        ...hangUps(p.status).map((h, i) => ({
          id: i === 0 ? "hangup" : "hangup-second",
          words: h.words,
          icon: PhoneOffIcon,
          keywords: ["caller", "hang up", "call"],
          shortcut: h.first ? sc(ctx, "hangup") : undefined,
          disabled: h.off !== undefined,
          hint: h.off,
          run: send(ctx, { cmd: "hangup", from: h.from }),
        })),
        // the operator's settings again, in the phone's form; the core refuses with a notice where the phone's network
        // lacks what they carry
        ...settingsOffered(p.face, p.options).map((what) => ({
          id: what === "internet" ? "settings" : `settings-${what}`,
          words: SEND_SETTINGS[what],
          icon: SETTINGS_ICONS[what],
          keywords: ["settings", "over the air", "provisioning"],
          run: send(ctx, { cmd: "settings", what }),
        })),
      ];
    },
  },
  {
    // each accessory a connector takes and a key carries, ticked while in (as the configuration rows read it), in their
    // own submenu (they would make the Phone menu too long); the Pop-Port's are its one choice, the next registration's
    id: "connectors",
    menu: "Phone",
    kind: "ticks",
    sub: () => ({ title: "Connectors" }),
    at: ["menubar"],
    items: (ctx, p) => {
      const s = p.status;
      const plugs: Item[] = p.face.connectors
        .filter((c) => c.kind !== "pop-port")
        .flatMap((c) =>
          c.options
            .filter((o) => o.key !== null && o.key !== undefined)
            .map((o) => ({
              id: `plug-${c.id}-${o.id}`,
              words: o.title,
              icon: PlugIcon,
              on: pinIn(c.kind, s, p.options),
              run: send(ctx, { cmd: "plug", connector: c.id, accessory: o.id }),
            })),
        );
      // the headset's button: the hook key; greyed, said why, with nothing in that has a button
      const hook = p.face.names.includes("hook");
      const pressable = buttonIn(p.face, s);
      const button: Item = {
        id: "headset-button",
        words: "Press the headset button",
        disabled: !pressable,
        hint: pressable ? undefined : plugState(s, "hook", false)?.words,
        run: send(ctx, { cmd: "headset_button" }),
      };
      // a wireless headset, of a phone with Bluetooth: near it or not, and its button while it is
      const near = p.options.bluetooth_headset;
      const stands = ctx.s.content.headset;
      const air: Item[] = [
        {
          id: "bluetooth-headset",
          words: BLUETOOTH_HEADSET.title,
          icon: HeadsetIcon,
          on: near,
          run: () => {
            ctx.s.changeRunning({ bluetooth_headset: !near });
          },
        },
        {
          id: "bluetooth-headset-button",
          words: BLUETOOTH_HEADSET.press,
          disabled: stands?.connected !== true,
          hint: stands?.connected === true ? undefined : headsetWords(stands),
          run: () => {
            ctx.s.pressHeadset();
          },
        },
      ];
      return [...plugs, ...(hook ? [button] : []), ...(p.face.bluetooth === true ? air.slice(0, near ? 2 : 1) : [])];
    },
  },
  {
    // the Pop-Port's one choice, as the configuration's and Actions' rows: where the menus have submenus, one of its
    // own, none and then what it takes, the one in force chosen
    id: "pop-port",
    menu: "Phone",
    kind: "choice",
    sub: (ctx) => {
      const port = ctx.s.phone === null ? null : popPortOf(ctx.s.phone);
      const now = port?.choices.find((c) => c.value === port.now)?.label;
      return now === undefined ? { title: "Pop-Port" } : { title: "Pop-Port", aside: now };
    },
    at: ["menubar"],
    items: (ctx, p) => {
      const port = popPortOf(p);
      if (port === null || noSubmenus(ctx)) return [];
      return port.choices.map((c) => ({
        id: `pop-port-${c.value === "" ? "none" : c.value}`,
        words: c.label,
        on: port.now === c.value,
        run: () => {
          if (port.now !== c.value) ctx.s.choosePopPort(c.value);
        },
      }));
    },
  },
  {
    // where the menus have no submenus (a narrow window's, a tablet's), the choice is one row saying what is in, which
    // opens Actions at its Connectors, where the choice stands: the menu keeps its length
    id: "pop-port-row",
    menu: "Phone",
    kind: "actions",
    joined: true,
    at: ["menubar"],
    items: (ctx, p) => {
      const port = popPortOf(p);
      if (port === null || !noSubmenus(ctx)) return [];
      const now = port.choices.find((c) => c.value === port.now)?.label ?? POP_PORT_NONE;
      return [
        {
          id: "pop-port-open",
          words: `Pop-Port: ${now}…`,
          icon: PlugIcon,
          run: () => {
            ctx.s.setMenu(true, "actions", "connectors");
          },
        },
      ];
    },
  },
  {
    // a phone with a functional cover's contacts (the 3220's Fun Shell): wave messages as the emulator's own
    // illustration, never the phone's
    id: "wave",
    menu: "Phone",
    kind: "actions",
    joined: true,
    at: ["menubar", "palette"],
    items: (ctx, p) =>
      p.face.connectors.some((c) => c.kind === "functional-cover" && c.options[0]?.id === "fun-shell")
        ? [
            {
              id: "wave",
              words: "Wave a message…",
              icon: WavesIcon,
              run: () => {
                ctx.s.openDialog("wave");
              },
            },
          ]
        : [],
  },
  {
    id: "sounds",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx) =>
      ctx.s.dsp === "lle"
        ? [
            {
              id: "sounds",
              words: `Captured sounds (${String(ctx.s.sounds.length)})`,
              icon: WavesIcon,
              run: () => {
                ctx.s.openDialog("sounds");
              },
            },
          ]
        : [],
  },
  {
    id: "install",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx) => {
      // onto its memory card, with no queue
      const add = (id: string): Item => ({
        id,
        words: ADD_FILES,
        icon: FilePlusIcon,
        keywords: ["install content", "memory card", "app", "game", "jar", "sis"],
        run: () => {
          ctx.s.pick("card");
        },
      });
      if (installsByCard(ctx.s)) return [add("install")];
      if (!ctx.s.content.available || (runningEarly(ctx.s) === null && !takesContent(ctx.s))) return [];
      // a phone still being brought up that takes none yet: greyed, why beside it, with no queue
      const can = runningInstalls(ctx.s);
      const install: Item = {
        id: "install",
        words: "Install content…",
        icon: PackagePlusIcon,
        ...(can ? {} : { disabled: true, hint: notYet(runningEarly(ctx.s) ?? "phone") }),
        run: () => {
          ctx.s.pick("content");
        },
      };
      if (!can) return [install];
      return [
        install,
        {
          id: "queue",
          words: queueWords(ctx.s.content.came),
          icon: PackagePlusIcon,
          run: () => {
            ctx.s.showContent(true);
          },
        },
        // a link takes content, and none reaches the phone's folders
        ...(addsByCard(ctx.s) ? [add("add-files")] : []),
      ];
    },
  },
  {
    // the phone's own files, off the phone: the whole of it at once, and the section
    id: "phone-files",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx) => {
      const early = runningEarly(ctx.s);
      if (!runningFiles(ctx.s)) {
        // a phone still being brought up says that its content is not shown yet; another has none to show
        return early === null || !hostCan(ctx.s, "phone_files")
          ? []
          : [
              {
                id: "phone-files",
                words: FILES_TITLE,
                icon: FolderIcon,
                disabled: true,
                hint: notYet(early),
                run: () => undefined,
              },
            ];
      }
      return [
        {
          id: "export-files",
          words: EXPORT_ALL,
          icon: FolderDownIcon,
          keywords: ["export everything", "files", "photos", "backup", "save all", "zip"],
          run: () => {
            ctx.s.showExport("");
          },
        },
        {
          id: "phone-files",
          words: FILES_TITLE,
          icon: FolderIcon,
          keywords: ["phone files", "photos", "pictures", "sounds", "gallery", "save", "browse"],
          run: () => {
            ctx.s.setMenu(true, "files");
          },
        },
      ];
    },
  },
  {
    id: "stop",
    menu: "Phone",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx) => [
      {
        id: "close",
        words: "Stop…",
        title: "Stop the phone…",
        icon: StopIcon,
        shortcut: sc(ctx, "close"),
        keywords: ["quit", "close", "home", "all phones"],
        run: run(ctx, "close"),
      },
    ],
  },
  // — Emulator —
  {
    // Pause while the phone runs, Resume while it is paused
    id: "pause",
    menu: "Emulator",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx, p) => [
      {
        id: "pause",
        words: p.status.paused ? "Resume" : "Pause",
        icon: p.status.paused ? PlayIcon : PauseIcon,
        shortcut: sc(ctx, "pause"),
        run: run(ctx, "pause"),
      },
    ],
  },
  {
    // the speed, a choice of two: the shortcut beside the one it would choose
    id: "speed",
    menu: "Emulator",
    kind: "choice",
    label: SPEED.title,
    joined: true,
    at: ["menubar", "palette"],
    items: (ctx, p) =>
      (["realtime", "unlimited"] as const).map((v) => {
        const fast = v === "unlimited";
        return {
          id: `speed-${v}`,
          words: SPEED[v],
          icon: ZapIcon,
          on: p.status.fast === fast,
          shortcut: p.status.fast === fast ? undefined : sc(ctx, "speed"),
          keywords: ["speed", "fast", "real time"],
          run: () => {
            if (p.status.fast !== fast) ctx.s.phoneCommand({ cmd: "full_speed", on: fast });
          },
        };
      }),
  },
  {
    id: "snapshots",
    menu: "Emulator",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx, p) => [
      { id: "save", words: "Save snapshot", icon: SaveIcon, shortcut: sc(ctx, "save"), run: run(ctx, "save") },
      ...(canPick(ctx.s)
        ? [
            {
              id: "load",
              words: "Load snapshot file…",
              icon: UploadIcon,
              shortcut: sc(ctx, "load"),
              run: run(ctx, "load"),
            },
          ]
        : []),
      {
        id: "load-last",
        words: "Load the last snapshot",
        icon: HistoryIcon,
        shortcut: sc(ctx, "load-last"),
        run: run(ctx, "load-last"),
      },
      // the capture a failure left
      ...(p.rewind
        ? [
            {
              id: "rewind",
              words: "Start from before the failure",
              icon: HistoryIcon,
              keywords: ["rewind"],
              at: ["palette"] as const,
              run: () => {
                const path = p.rewind?.path;
                if (path !== undefined) void ctx.s.restart({ snapshot: path });
              },
            },
          ]
        : []),
      {
        id: "snapshots",
        words: "Snapshots",
        icon: HistoryIcon,
        run: () => {
          ctx.s.setMenu(true, "snapshots");
        },
      },
    ],
  },
  {
    id: "files",
    menu: "Emulator",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx) => {
      const hostFiles = hostCan(ctx.s, "host_files");
      return [
        {
          id: "screenshot",
          words: "Screenshot",
          icon: CameraIcon,
          shortcut: sc(ctx, "screenshot"),
          run: run(ctx, "screenshot"),
        },
        ...(ctx.s.phone?.face.card_slot === true
          ? [
              {
                id: "memory-card",
                words: `${CARD_TITLE}…`,
                icon: MemoryCardIcon,
                keywords: ["mmc", "insert", "take out"],
                run: () => {
                  ctx.s.showCard(ctx.s.phone?.key ?? null);
                },
              },
            ]
          : []),
        ...(canDo(ctx.s, "export")
          ? [
              {
                id: "export",
                words: `${EXPORT_INSTANCE}…`,
                icon: DownloadIcon,
                run: () => {
                  ctx.s.showInstance("");
                },
              },
            ]
          : []),
        ...(hostFiles
          ? [
              {
                id: "folder",
                words: "Open folder",
                icon: FolderSearchIcon,
                keywords: ["snapshots", "screenshots"],
                run: () => {
                  ctx.s.openFolder("");
                },
              },
            ]
          : []),
      ];
    },
  },
  ...(["camera", "mic"] as const).map((kind): PhoneRegistration => ({
    // where the core's host has them: its cameras and microphones, switched while the phone runs (the cameras for a
    // phone with a camera)
    id: `live-${kind}`,
    menu: "Emulator",
    kind: "choice",
    label: kind === "camera" ? "Camera" : "Microphone",
    joined: kind === "mic",
    at: ["menubar"],
    items: (ctx, p) => {
      if (!hostCan(ctx.s, "host_capture") || (kind === "camera" && !p.face.abilities.camera)) return [];
      const now = kind === "camera" ? p.status.live_camera : p.status.live_mic;
      return [
        { id: `${kind}-own`, words: "Not live", on: now === null, run: () => ctx.s.switchLive(kind, null) },
        ...ctx.s.live[kind].devices.map((d) => ({
          id: `${kind}-${d.id}`,
          words: `Live: ${d.label}`,
          on: now === d.id,
          run: () => ctx.s.switchLive(kind, d.id),
        })),
      ];
    },
  })),
  {
    id: "live-find",
    menu: "Emulator",
    kind: "actions",
    joined: true,
    at: ["menubar"],
    items: (ctx, p) => {
      if (!hostCan(ctx.s, "host_capture")) return [];
      return [
        {
          id: "live-find",
          words: "Find devices",
          run: () => {
            if (p.face.abilities.camera) void ctx.s.listLive("camera");
            void ctx.s.listLive("mic");
          },
        },
      ];
    },
  },
  {
    id: "config",
    menu: "Emulator",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx) => [
      {
        id: "options",
        words: "Configuration",
        icon: SettingsIcon,
        keywords: ["options", "restart"],
        run: () => {
          ctx.s.setMenu(true, "config");
        },
      },
    ],
  },
  // — View —
  // in one order for every phone and window: what a state forbids now is grey in its place and says why; what a phone can
  // never use is left out, and such rows come after those that every phone has
  {
    // the ways a phone is shown (`../../../model/skin/shownAs.ts`'s `waysOf`), of a phone with more than one: whole, its
    // display large with its keys laid out again round it, or that display across the top of a page that stands. The
    // same rows in every position: what the one shown forbids is grey
    id: "shown-as",
    menu: "View",
    kind: "choice",
    compact: "rows",
    label: "Shown as",
    at: ["menubar", "palette", "view", "stage"],
    items: (ctx, p) =>
      waysNow(ctx, p).map(({ id, on, waits }) => ({
        id: `as-${id}`,
        words: WAYS[id],
        title: `Shown as: ${WAYS[id]}`,
        icon: ScanIcon,
        keywords: [
          ...["arrangement", "close up", "keyboard", "large", "whole", "portrait"],
          ...(id === "large" ? ["large display"] : []),
        ],
        on,
        ...greyed(waits),
        run: () => {
          // chosen on a page on its side it is for there alone: the upright one stays as it was
          const across = id === "upright";
          if (across || ctx.s.shownOn !== "sideways") ctx.s.setUpright(across);
          ctx.s.showAs(across ? "large" : id, across ? "upright" : undefined);
        },
      })),
  },
  {
    // the bars away, the phone on the whole screen (`../immersive.ts`)
    id: "immersive",
    menu: "View",
    kind: "ticks",
    compact: "switch",
    at: ["menubar", "palette", "view", "stage"],
    items: ({ s, full }) =>
      full === null
        ? []
        : [
            {
              id: "immersive",
              words: FULL_SCREEN.words,
              title: full ? FULL_SCREEN.leave : FULL_SCREEN.words,
              keywords: ["fullscreen", "hide the bars", "immersive"],
              icon: full ? Minimize2Icon : Maximize2Icon,
              on: full,
              run: () => {
                setImmersiveFrom(s, !full);
              },
            },
          ],
  },
  {
    id: "zoom",
    menu: "View",
    kind: "actions",
    at: ["menubar", "palette"],
    items: (ctx, p) => [
      {
        id: "zoom-in",
        words: "Larger screen",
        icon: PlusIcon,
        shortcut: sc(ctx, "zoom-in"),
        disabled: p.scale >= mostOf(p.measure),
        run: run(ctx, "zoom-in"),
      },
      {
        id: "zoom-out",
        words: "Smaller screen",
        icon: MinusIcon,
        shortcut: sc(ctx, "zoom-out"),
        disabled: isLeast(p.size, p.scale, p.measure),
        run: run(ctx, "zoom-out"),
      },
    ],
  },
  {
    // the screen's sizes: Fit, Real size and each scale (in their own submenu where the menus have room, else eleven
    // radios would sit between the zoom and the looks), the size in force beside its name
    id: "size",
    menu: "View",
    kind: "choice",
    label: "Screen size",
    compact: "stepper",
    sub: (ctx) => {
      const p = ctx.s.phone;
      const aside =
        p === null
          ? ""
          : p.size === "fit"
            ? // a sheet's row has *Fit* in it
              `${ctx.narrow ? "" : "Fit ("}${String(shownTimes(p.size, p.scale, p.measure))}×${ctx.narrow ? "" : ")"}`
            : sizeWords(p.size, shownTimes(p.size, p.scale, p.measure), p.measure?.real ?? null);
      return { title: "Screen size", aside };
    },
    at: ["menubar", "palette", "view"],
    items: (ctx, p) => {
      const real = p.measure?.real ?? null;
      const fit = p.size === "fit";
      const least = p.measure?.least ?? 1;
      const steps = ctx.narrow ? [] : Array.from({ length: mostOf(p.measure) - least + 1 }, (_, i) => least + i);
      return [
        // a sheet's stepper: its steps at its ends (the menus have Larger and Smaller screen)
        {
          id: "size-less",
          words: "Smaller screen",
          step: -1 as const,
          disabled: isLeast(p.size, p.scale, p.measure),
          at: ["view"] as const,
          run: run(ctx, "zoom-out"),
        },
        {
          id: "fit",
          short: "Fit",
          words: ctx.narrow
            ? `Fit${fit ? ` (${String(shownTimes(p.size, p.scale, p.measure))}×)` : ""}`
            : `Fit${p.measure ? ` (${String(fitTimes(p.measure))}×)` : ""}`,
          title: "Fit",
          icon: MonitorIcon,
          shortcut: sc(ctx, "zoom-fit"),
          on: fit,
          run: () => {
            ctx.s.setScale("fit");
          },
        },
        {
          id: "real",
          words: `Real size${
            real === null ? " (not measured)" : ctx.narrow ? "" : ` (${realNear(real) ? "" : "≈ "}${String(real.n)}×)`
          }`,
          title: "Real size",
          short: "Real",
          icon: RulerIcon,
          keywords: ["actual", "physical", "1:1"],
          disabled: real === null,
          on: p.size === "real",
          run: () => {
            ctx.s.setScale("real");
          },
        },
        {
          id: "size-more",
          words: "Larger screen",
          step: 1 as const,
          disabled: p.scale >= mostOf(p.measure),
          at: ["view"] as const,
          run: run(ctx, "zoom-in"),
        },
        ...steps.map((n) => ({
          id: `scale-${String(n)}`,
          words: `Screen ${String(n)}×`,
          on: p.size !== "fit" && p.size !== "real" && p.scale === n,
          at: ["menubar"] as const,
          run: () => {
            ctx.s.setScale(n);
          },
        })),
      ];
    },
  },
  {
    // every look offered: its picture looks, then the drawn ones (by kind in plain words, the skin's title as the
    // hint); on a phone without a photo, *No phone photo*
    id: "look",
    menu: "View",
    kind: "choice",
    label: "Look",
    compact: "select",
    at: ["menubar", "palette", "view", "stage"],
    items: (ctx, p) => {
      const whole = inLarge(ctx, WHOLE_ONLY);
      const v = viewsOf(p);
      const current = v.presenter.skin ? lookValue(v.presenter.skin) : "drawn:";
      const offered = offeredSkins(p.face);
      const many = offered.length > 1;
      return [
        ...(p.face.skins.some((s) => s.kind === "picture")
          ? []
          : [
              {
                id: "photo:",
                words: "No phone photo",
                disabled: true,
                ...whole,
                at: ["menubar"] as const,
                run: () => undefined,
              },
            ]),
        ...offered.map((k) => {
          const value = k.skin ? lookValue(k.skin) : "drawn:";
          const name = k.skin ? lookName(k.skin, p.face.skins) : "Generic";
          return {
            id: value,
            words: name,
            title: name,
            short: name,
            hint: k.skin ? lookTitle(k.skin) : undefined,
            icon: PaletteIcon,
            keywords: ["look", "photo", "generic"],
            on: value === current,
            ...whole,
            // the palette offers a look only where there is a choice
            ...(many ? {} : { at: ["menubar", "view", "stage"] as const }),
            run: () => {
              if (value === current) return;
              const l = lookOf(value);
              ctx.s.setLook(l.look, l.skin);
            },
          };
        }),
      ];
    },
  },
  {
    // the pose shown, on a phone of more than its one button (`move`) goes between
    id: "pose",
    menu: "View",
    kind: "choice",
    label: "Pose",
    compact: "segments",
    at: ["menubar", "palette", "view", "stage"],
    items: (ctx, p) => {
      const v = viewsOf(p);
      if (!posesListed(p.face)) return [];
      return p.face.poses.map((pose, i) => ({
        id: `pose-${pose.id}`,
        words: pose.title === "" ? pose.id : pose.title,
        title: `Pose: ${pose.title === "" ? pose.id : pose.title}`,
        keywords: ["pose", "open", "closed", "fold", "flip"],
        icon: SmartphoneIcon,
        on: v.pose === i,
        run: () => {
          ctx.s.setPose(i);
        },
      }));
    },
  },
  {
    // the views of the skin shown, ticked (never the last one off)
    id: "views",
    menu: "View",
    kind: "ticks",
    label: "Views",
    compact: "chips",
    at: ["menubar", "palette", "view", "stage"],
    items: (ctx, p) => {
      const v = viewsOf(p);
      const why = viewsWait(ctx, p);
      if (why === undefined) return [];
      return v.views.map((view) => {
        const on = v.shown.includes(view.id);
        return {
          id: `view-${view.id}`,
          words: view.title,
          title: `View: ${on ? "hide" : "show"} ${view.title}`,
          keywords: ["views", "side", "back", "left", "right"],
          icon: LayersIcon,
          on,
          disabled: on && v.shown.length <= 1,
          ...greyed(why),
          run: () => {
            const next = ticked(v.presenter, v.pose, p.options.views, v.shown, view.id, !on);
            ctx.s.setViews(next, showingWords(v.views.filter((x) => next.includes(x.id))));
          },
        };
      });
    },
  },
  {
    id: "only-view",
    menu: "View",
    kind: "actions",
    sub: () => ({ title: "Only this view" }),
    joined: true,
    at: ["menubar", "stage"],
    items: (ctx, p) => {
      const v = viewsOf(p);
      const why = viewsWait(ctx, p);
      if (why === undefined) return [];
      return v.views.map((view) => ({
        id: `only-${view.id}`,
        words: view.title,
        ...greyed(why),
        run: () => {
          const next = only(v.presenter, v.pose, p.options.views, view.id);
          ctx.s.setViews(next, showingWords(v.views.filter((x) => next.includes(x.id))));
        },
      }));
    },
  },
  {
    // a finger aims before the pen touches, on a phone whose display takes touch (`../../../model/input/aim.ts`)
    id: "precise-pen",
    menu: "View",
    kind: "ticks",
    compact: "switch",
    at: ["menubar", "palette", "view"],
    items: (ctx, p) => {
      if (ctx.finger !== true || !p.face.displays.some((d) => d.touch)) return [];
      const on = ctx.s.precisePens.has(p.key);
      return [
        {
          id: "precise-pen",
          words: PRECISE_PEN,
          keywords: ["stylus", "touch", "aim", "magnifier", "loupe", "small"],
          icon: CrosshairIcon,
          on,
          run: () => {
            ctx.s.setPrecisePen(p.key, !on);
          },
        },
      ];
    },
  },
  {
    // on the keys an upright page draws for the display's words, those words as they are now, for a person who wants them
    // there: a program that fills the display has none (`../closeup/WordCopy.tsx`)
    id: "command-words",
    menu: "View",
    kind: "ticks",
    compact: "switch",
    at: ["palette", "view"],
    items: (ctx, p) => {
      if (!ctx.narrow || !hasWays(p.face) || !p.face.displays.some((d) => d.commands !== undefined)) return [];
      const on = ctx.s.commandWords[p.key] === true;
      return [
        {
          id: "command-words",
          words: COMMAND_WORDS,
          keywords: ["labels", "copy", "softkeys", "buttons", "upright"],
          icon: PanelRightIcon,
          on,
          ...greyed(commandsWait(ctx, p)),
          run: () => {
            ctx.s.setCommandWords(!on);
          },
        },
      ];
    },
  },
  {
    // whether the page turns with a phone that lies on its side (`../closeup/usePageTurn.ts`): by how the device is
    // held, where its system may have to be asked first, or by the person's word
    id: "turn-with",
    menu: "View",
    kind: "ticks",
    compact: "switch",
    at: ["palette", "view"],
    items: (ctx, p) => {
      if (!ctx.narrow || !hasWays(p.face)) return [];
      const on = followed(ctx.s);
      return [
        {
          id: "turn-with",
          words: FOLLOW,
          icon: RotateCwSquareIcon,
          keywords: ["sideways", "sensor", "rotate"],
          on,
          ...greyed(turnWaits(ctx, p)),
          run: () => {
            if (on) ctx.s.setPageTurn({ sensor: false });
            else followPhone(ctx.s);
          },
        },
      ];
    },
  },
  {
    id: "turn-round",
    menu: "View",
    kind: "actions",
    compact: "rows",
    at: ["palette", "view"],
    items: (ctx, p) =>
      !ctx.narrow || !hasWays(p.face)
        ? []
        : [
            {
              id: "turn-round",
              words: roundWords(ctx.s.pageTurn.times),
              icon: RefreshCwIcon,
              keywords: ["page", "bar", "round", "rotate", "sideways", "left", "right"],
              ...greyed(turnWaits(ctx, p) ?? (followed(ctx.s) ? `${FOLLOW} is on` : null)),
              run: () => {
                turnRound(ctx.s);
              },
            },
          ],
  },
  {
    // the light's sliders are the Configuration section's (a menu item holds none); under every stage (under Minimal
    // the section says why there is no light to set). Its own group, apart from the stages to choose: it opens the
    // section's row
    id: "stage-light",
    menu: "View",
    kind: "actions",
    at: ["stage"],
    items: (ctx) => [
      {
        id: "stage-light",
        words: "Strength and saturation…",
        icon: SlidersHorizontalIcon,
        run: () => {
          showStageControls(ctx.s);
        },
      },
    ],
  },
  {
    // the menu, expanded or collapsed, and each section (the developer's only while its options are shown)
    id: "menu",
    menu: "View",
    kind: "actions",
    at: ["palette"],
    items: (ctx, p) => [
      {
        id: "menu",
        words: menuShown(ctx.s.menu) ? "Hide menu" : "Show menu",
        keywords: ["panel", "sidebar", "inspector", "sections"],
        icon: PanelLeftIcon,
        run: () => {
          ctx.s.setMenu(!menuShown(ctx.s.menu));
        },
      },
      ...sectionsShown(ctx.s.developer).map(({ id, words, icon }) => ({
        id: `menu-${id}`,
        words: `Menu: ${words}`,
        keywords: ["section", "panel", "inspector"],
        icon,
        run: () => {
          ctx.s.setMenu(true, id);
        },
      })),
      // Status, at its camera and microphone
      {
        id: "menu-media",
        words: `Menu: Status › ${mediaTitle(p.face.abilities.camera)}`,
        keywords: ["media", "microphone", "sound", ...(p.face.abilities.camera ? ["camera", "picture"] : [])],
        icon: p.face.abilities.camera ? CameraIcon : MicIcon,
        run: () => {
          ctx.s.setMenu(true, "status", MEDIA_GROUP);
        },
      },
    ],
  },
  {
    // the sections the phone's sheet has no tab for, the logs first (the key map is Help's, below)
    id: "pages",
    menu: "View",
    kind: "actions",
    at: ["more"],
    items: (ctx) =>
      sheetPages(sectionsShown(ctx.s.developer))
        .filter((s) => s.id !== "keyboard")
        .map(({ id, words, icon }) => ({
          id: `page-${id}`,
          words,
          icon,
          run: () => {
            ctx.s.setMenu(true, id);
          },
        })),
  },
  // — Help —
  {
    // the quick guide, a group of its own at the menu's top
    id: "guide",
    menu: "Help",
    kind: "actions",
    at: ["menubar", "palette", "more"],
    items: (ctx) => [
      {
        id: "guide",
        words: GUIDE_TITLE,
        keywords: GUIDE_KEYWORDS,
        icon: CircleHelpIcon,
        run: () => {
          ctx.s.openDialog("guide");
        },
      },
    ],
  },
  {
    id: "keymap",
    menu: "Help",
    kind: "actions",
    at: ["menubar", "palette", "more"],
    items: (ctx) => [
      {
        id: "keymap",
        words: "Keyboard map",
        icon: KeyboardIcon,
        shortcut: sc(ctx, "keymap"),
        run: run(ctx, "keymap"),
      },
      {
        id: "keymap-reload",
        words: "Reload keyboard map",
        icon: RefreshCwIcon,
        shortcut: sc(ctx, "keymap-reload"),
        run: run(ctx, "keymap-reload"),
      },
      {
        id: "editor",
        words: "Edit keyboard map…",
        icon: KeyboardIcon,
        run: () => {
          ctx.s.openDialog("editor");
        },
      },
    ],
  },
  {
    id: "about",
    menu: "Help",
    kind: "actions",
    at: ["menubar", "palette", "more"],
    items: (ctx) => [
      {
        id: "about",
        words: "About this phone",
        icon: SmartphoneIcon,
        run: () => {
          ctx.s.openDialog("about");
        },
      },
      {
        id: "credits",
        words: CREDITS_TITLE,
        keywords: [
          "credits",
          "licence",
          "license",
          "attribution",
          "notices",
          "contributors",
          "thanks",
          "acknowledgements",
          "music",
          "sounds",
          "radio",
          "pictures",
        ],
        icon: ScrollTextIcon,
        run: () => {
          ctx.s.openDialog("credits");
        },
      },
    ],
  },
  {
    // the privacy notice's words in a small dialog: a phone's sheet's (the desktop's top bar shows Privacy, the palette
    // its own)
    id: "privacy",
    menu: "Help",
    kind: "actions",
    at: ["more"],
    items: (ctx) => [
      {
        id: "privacy",
        words: PRIVACY_TITLE,
        run: () => {
          ctx.s.openDialog("privacy");
        },
      },
    ],
  },
  {
    // the palette itself, where no key opens it (a phone's sheet)
    id: "palette",
    menu: "Help",
    kind: "actions",
    at: ["more"],
    items: (ctx) => [
      {
        id: "palette",
        words: "Commands…",
        icon: SearchIcon,
        run: () => {
          ctx.s.setPalette(true);
        },
      },
    ],
  },
  {
    // the project's pages, one group: in a browser the landing site beside a hosted app (same tab: leaving asks first
    // while the phone runs); on both hosts the source on GitHub, the vote for the next phone and the roadmap, outside
    // pages (a new tab, and on the desktop the system's browser: the desktop app's window hands every new window to
    // it), and *Try other projects* (its dialog of other people's projects' links); first, in a browser on Android, the
    // Android app's download
    id: "links",
    menu: "Help",
    kind: "actions",
    at: ["menubar", "more"],
    items: (ctx) => {
      // a hosted app's own website (the desktop app has none: it has no tab to leave for one)
      const site = ctx.links?.site ?? null;
      return [
        // (not over a phone it doesn't run)
        ...(ctx.links?.android === true && !isEarly(cardOf(ctx.s, ctx.s.phone?.key ?? null)?.product ?? "")
          ? [
              {
                id: "android",
                words: ANDROID_WORDS,
                icon: SmartphoneIcon,
                href: ANDROID_DOWNLOAD,
                external: true,
                run: () => {
                  window.open(ANDROID_DOWNLOAD, "_blank", "noopener,noreferrer");
                },
              },
            ]
          : []),
        ...(site === null
          ? []
          : [
              {
                id: "site",
                words: "Website",
                icon: GlobeIcon,
                href: site,
                // the same tab: leaving asks first while the phone runs
                run: () => {
                  window.location.assign(site);
                },
              },
            ]),
        {
          id: "source",
          words: "GitHub",
          icon: CodeXmlIcon,
          href: REPOSITORY,
          external: true,
          run: () => {
            window.open(REPOSITORY, "_blank", "noopener,noreferrer");
          },
        },
        {
          id: "vote",
          words: VOTE_WORDS,
          icon: VoteIcon,
          href: PHONE_VOTE,
          external: true,
          run: () => {
            window.open(PHONE_VOTE, "_blank", "noopener,noreferrer");
          },
        },
        {
          id: "roadmap",
          words: ROADMAP_WORDS,
          icon: MapIcon,
          href: ROADMAP_URL,
          external: true,
          run: () => {
            window.open(ROADMAP_URL, "_blank", "noopener,noreferrer");
          },
        },
        {
          id: "emulators",
          words: EMULATORS_WORDS,
          icon: UsersIcon,
          run: () => {
            ctx.s.openDialog("emulators");
          },
        },
      ];
    },
  },
];

/** The appearance registrations while a phone runs (`../../theme`'s): the View sheet's Appearance group, and the
 *  stage's own in the stage's View menu. */
const APPEARANCE: readonly Registration[] = appearanceIn<Ctx, Placement, Menu>(
  ({ s }) => s,
  ["appearance"],
  "View",
).map((r) => ({
  ...r,
  ...(r.id === "stage" ? { at: ["appearance", "stage"] as const } : {}),
  items: (ctx: Ctx) => (ctx.s.phone === null ? [] : r.items(ctx)),
}));

/** The registrations in menu order: the appearance's before the stage's light, which joins the stage's choice. */
export const COMMANDS: readonly Registration[] = PHONE.flatMap((r) =>
  r.id === "stage-light" ? [...APPEARANCE, onPhone(r)] : [onPhone(r)],
);

/** The running phone's scope of the app's command service (`../../../app/commands.ts`): its registrations and the
 *  window commands by name (`../../../store/windowCommands.ts`: what the keys run), offered while a phone runs. */
export const PHONE_SCOPE: Scope<Ctx, Placement, Menu> = {
  id: "phone",
  active: (ctx) => ctx.s.phone !== null,
  registrations: COMMANDS,
  commands: WINDOW_COMMANDS.map((w) => ({
    id: w.id,
    can: (ctx: Ctx) => w.can?.(ctx.s) !== false,
    run: (ctx: Ctx) => {
      w.run(ctx.s);
    },
  })),
};

/** The running phone's placements as its views read them (`./useItems.ts`): its scope alone, since the page's scopes
 *  place nothing in the menu bar, the View sheet, the stage's menu or the sheet's ⋯. */
export const PHONE_COMMANDS = createCommandService([PHONE_SCOPE]);

/** What a placement shows for a state: the kit's `itemsFor` over this app's registrations. */
export function itemsFor(placement: Placement, ctx: Ctx, registry: readonly Registration[] = COMMANDS): Placed[] {
  return kitItemsFor(placement, ctx, registry);
}

export { titleOf };
