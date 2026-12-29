// SPDX-License-Identifier: MPL-2.0
// The page's own commands, one registration each (`docs/architecture/ui.md#how-to-add`; `@ngfxe/ui-kit/registry`),
// placed in the command palette (`./CommandPalette.tsx`) under headings that mirror Home: *Start new* (each model's
// page, a flash image imported), *Start* (each phone), *Phone instances* (the imports, each phone's configuration,
// snapshots, export and files; no Refresh, the list stays current by itself), then *Go to* (all phones from another
// page, the Skins page, the keyboard map's editor) and *Help* (the quick guide, a running phone's Help menu's first).
// Everywhere: the appearance (`../features/theme`'s registration), the developer options, the diagnostics and Privacy,
// and under *Help* *Try other emulators* (its dialog, `../features/emulators`), as the top bars' button opens it. The
// running phone's commands are its own registry's (`../features/phone/registry/commands.ts`). Every item is a store
// action, so the palette adds no behaviour. Scopes in the command service (`./commands.ts`): Home's while no phone
// runs; the appearance's and the page's own always, with the palette's own key (Ctrl K, ⌘K on a Mac: `PAGE_KEYS`).

import {
  ActivityIcon,
  BellIcon,
  CircleHelpIcon,
  SwatchBookIcon,
  DownloadIcon,
  FileUpIcon,
  FolderOpenIcon,
  FolderSearchIcon,
  HardDriveIcon,
  HistoryIcon,
  KeyboardIcon,
  LayoutGridIcon,
  PlayIcon,
  PlusIcon,
  ScrollTextIcon,
  SettingsIcon,
  ShieldCheckIcon,
  UsersIcon,
  WrenchIcon,
} from "lucide-react";

import { EMULATORS_KEYWORDS, EMULATORS_WORDS } from "../model/emulators/words";
import { CREDITS_TITLE } from "../model/credits/words";
import { GUIDE_KEYWORDS, GUIDE_TITLE } from "../model/guide/quickGuide";
import { ALL_PHONES } from "../model/home/words";
import { NOTICES_KEYWORDS, NOTICES_TITLE } from "../model/notices/recent";
import { PRIVACY_TITLE } from "../model/privacy/notice";
import { MOVE_KEY } from "../model/skin/views";
import type { KeyBinding, Registration, Scope } from "@ngfxe/ui-kit/registry";
import { appearanceIn } from "../features/theme";
import { whyNot } from "../model/library/families";
import { modelsOf } from "../model/library/models";
import { hostCan } from "../store/can";
import { canDo, canPick } from "../store/context";
import type { AppState } from "../store/store";

/** Where the page's commands are placed: the palette. */
type PagePlacement = "palette";

/** The palette's headings for the page's commands, in order (Home's own, then the rest). */
export type PageMenu = "Start new" | "Start" | "Phone instances" | "Go to" | "Help" | "Appearance";

/** What the page's commands read: the app's state and its actions. */
interface PageCtx {
  s: AppState;
}

/** A registration of the page's. */
export type PageRegistration = Registration<PageCtx, PagePlacement, PageMenu>;

/** Home's commands and the phones', in the palette's order: offered at Home and on the pages it opens. */
export const HOME: readonly PageRegistration[] = [
  {
    id: "start-new",
    menu: "Start new",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) => [
      ...modelsOf(s).map((m) => ({
        id: `model-${m.product}`,
        words: `${m.model} (${m.product})`,
        keywords: [
          ...m.also,
          "start new",
          "new phone",
          "phone instance",
          "firmware",
          "flash image",
          "registry",
          "premade",
          "images",
          "build",
        ],
        icon: PlusIcon,
        run: () => s.openModel(m.product),
      })),
      // offered where the core's host takes files in from a picker
      ...(canPick(s)
        ? [{ id: "open", words: "Import flash image…", icon: FileUpIcon, run: () => s.pick("images") }]
        : []),
    ],
  },
  {
    id: "start",
    menu: "Start",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) =>
      (s.library?.phones ?? []).map((p) => ({
        id: `start-${p.key}`,
        words: `Start ${p.name}`,
        keywords: [p.model, p.firmware],
        icon: PlayIcon,
        disabled: whyNot(p, s) !== null || s.dspBusy || s.starting !== null,
        run: () => void s.startPhone(p.key),
      })),
  },
  {
    id: "instances",
    menu: "Phone instances",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) => [
      ...(canPick(s)
        ? [
            {
              id: "import",
              words: "Import phone instance…",
              keywords: ["zip", "export", "instance"],
              icon: FolderOpenIcon,
              run: () => s.pick("instance"),
            },
          ]
        : []),
      {
        id: "import-folder",
        words: "Import phone instance folder…",
        keywords: ["unzipped", "die cache"],
        icon: FolderOpenIcon,
        run: () => s.pick("folder"),
      },
      ...(s.library?.phones ?? []).flatMap((p) => [
        {
          id: `configure-${p.key}`,
          words: `Configure ${p.name}…`,
          icon: SettingsIcon,
          run: () => {
            s.select(p.key);
            s.openSheet({ kind: "configure", key: p.key });
          },
        },
        {
          id: `snapshots-${p.key}`,
          words: `Snapshots of ${p.name}…`,
          icon: HistoryIcon,
          run: () => s.openSheet({ kind: "snapshots", key: p.key }),
        },
        // offered where the row's menu offers them: Export where the host exports, the files where they are the
        // host's own
        ...(canDo(s, "export")
          ? [
              {
                id: `export-${p.key}`,
                words: `Export ${p.name}…`,
                icon: DownloadIcon,
                run: () => {
                  s.showInstance(p.key);
                },
              },
            ]
          : []),
        ...(hostCan(s, "host_files")
          ? [
              {
                id: `folder-${p.key}`,
                words: `Open ${p.name}'s folder`,
                icon: FolderSearchIcon,
                run: () => s.openFolder(p.key),
              },
            ]
          : []),
      ]),
    ],
  },
  {
    // the pages and the editor a door away: Home from a page it opened (not at Home itself)
    id: "go-to",
    menu: "Go to",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) => [
      ...(s.route === "home"
        ? []
        : [
            {
              id: "home",
              words: ALL_PHONES,
              keywords: ["home", "phones"],
              icon: LayoutGridIcon,
              run: () => s.goHome(),
            },
          ]),
      {
        id: "skins",
        words: "Skin editor",
        keywords: ["skins", "skin library", "import skin", "export skin", "duplicate skin"],
        icon: SwatchBookIcon,
        run: () => s.openSkins(),
      },
      { id: "keymap", words: "Edit keyboard map…", icon: KeyboardIcon, run: () => s.openDialog("editor") },
    ],
  },
  {
    // the quick guide, as the bars' Guide opens it (a running phone's is its Help menu's)
    id: "help",
    menu: "Help",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) => [
      {
        id: "guide",
        words: GUIDE_TITLE,
        keywords: GUIDE_KEYWORDS,
        icon: CircleHelpIcon,
        run: () => s.openDialog("guide"),
      },
      // Credits and notices: others' work in ngfxe, as the top bar opens it (a running phone's Help has its own)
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
          "pictures",
        ],
        icon: ScrollTextIcon,
        run: () => s.openDialog("credits"),
      },
    ],
  },
];

/** The appearance and the page's own, in the palette's order: offered everywhere. */
export const APPEARANCE: readonly PageRegistration[] = [
  // the theme's, the accent's and the stage's, as the Settings menu and the phone's View sheet have them
  ...appearanceIn<PageCtx, PagePlacement, PageMenu>(({ s }) => s, ["palette"], "Appearance"),
  {
    id: "page",
    menu: "Appearance",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) => [
      // the developer options: the Configuration section's switch, from anywhere (the menu's last section comes and
      // goes with it; this does not open it)
      {
        id: "developer",
        words: s.developer ? "Hide developer options" : "Show developer options",
        icon: WrenchIcon,
        keywords: ["debug", "dither"],
        run: () => s.setDeveloper(!s.developer),
      },
      // the page's environment and feature flags
      { id: "diagnostics", words: "Diagnostics", icon: ActivityIcon, run: () => s.openDialog("diagnostics") },
      // Privacy: the notice's words, as the top bar opens them
      {
        id: "privacy",
        words: PRIVACY_TITLE,
        keywords: ["data", "kept", "server", "gateway", "internet"],
        icon: ShieldCheckIcon,
        run: () => s.openDialog("privacy"),
      },
      // the notices said lately, whole, a toast gone before it was read among them
      {
        id: "notices",
        words: NOTICES_TITLE,
        keywords: NOTICES_KEYWORDS,
        icon: BellIcon,
        run: () => s.openDialog("notices"),
      },
      // what ngfxe keeps here, as the Settings menu opens it
      {
        id: "storage",
        words: "Storage",
        keywords: ["space", "disk", "clear", "leftovers", "data"],
        icon: HardDriveIcon,
        run: () => s.openDialog("storage"),
      },
    ],
  },
  {
    // other people's projects, as the top bars' link opens them: under Help, at Home and while a phone runs
    id: "emulators",
    menu: "Help",
    kind: "actions",
    at: ["palette"],
    items: ({ s }) => [
      {
        id: "emulators",
        words: EMULATORS_WORDS,
        keywords: EMULATORS_KEYWORDS,
        icon: UsersIcon,
        run: () => s.openDialog("emulators"),
      },
    ],
  },
];

/** Home's scope: offered while no phone runs (a running phone's page has its own). */
export const HOME_SCOPE: Scope<PageCtx, PagePlacement, PageMenu> = {
  id: "home",
  active: ({ s }) => s.phone === null,
  registrations: HOME,
};

/** The page's own scope, offered always: the appearance, the page's own commands and the palette's key (never while a
 *  dialog is open: the key is the dialog's then). */
export const PAGE_SCOPE: Scope<PageCtx, PagePlacement, PageMenu> = {
  id: "page",
  registrations: APPEARANCE,
  commands: [{ id: "palette", can: ({ s }) => s.dialog === null, run: ({ s }) => s.setPalette(!s.palette) }],
};

/** The page's own keys, by the command each runs (the core's key map binds the phone's, by their ids). */
export const PAGE_KEYS: readonly KeyBinding[] = [{ id: "palette", code: "KeyK", mod: true }];

/** The page's keys for the running phone that need no Ctrl: only where the phone's key map leaves the key. */
export const PHONE_PAGE_KEYS: readonly KeyBinding[] = [{ id: "move", code: MOVE_KEY }];
