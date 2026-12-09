// SPDX-License-Identifier: MPL-2.0
// The running phone's sections, one registration each (`docs/architecture/ui.md#how-to-add`): name, icon and body, in
// menu order, the developer's last and only while developer options are shown, the phone's files only for a phone whose
// files can be read (`sectionsShown`). Every placement reads this list alone (the desktop's rail and panel, the phone's
// sheet and tabs, the palette's *Menu: …*, the status bar's meters), so a section added here is in all of them. The
// phone's sheet has five tabs at most in every layout (`sheetTabs`); the rest are under its ⋯ (`sheetPages`).
//
// The sections: Actions (Pause and speed, power, connectors, keys the face has no place for, screenshot and exports, the
// network's messages and calls, the phone's files and installing), Phone content, Configuration, Keyboard (the phone's
// keys and the window's shortcuts), Snapshots, Status (readouts, camera and microphone, sound), Logs and, while *Show
// developer options* is on, Developer.

import {
  ActivityIcon,
  FolderIcon,
  HistoryIcon,
  KeyboardIcon,
  ScrollTextIcon,
  SlidersHorizontalIcon,
  WrenchIcon,
  ZapIcon,
} from "lucide-react";
import type { ComponentType, ReactNode } from "react";

import { menuSections, type MenuSection, type PhoneSession } from "../../../store/store";
import { ActionsTab } from "../sections/ActionsTab";
import { ConfigTab } from "../sections/ConfigTab";
import { DeveloperTab } from "../sections/DeveloperTab";
import { FilesTab } from "../sections/FilesTab";
import { KeyboardTab } from "../sections/KeyboardTab";
import { LogsTab } from "../sections/LogsTab";
import { SnapshotsTab } from "../sections/SnapshotsTab";
import { StatusTab } from "../sections/StatusTab";

/** A section of the running phone's menu: its name, icon (the rail shows icons alone) and body. */
export interface Section {
  id: MenuSection;
  /** Its name: the rail's tooltip, the panel's and sheet's title, its tab, the palette's *Menu: …*. */
  words: string;
  /** Its name in a word where a tab strip is narrow or a rail has words; the whole name stays its accessible one. */
  short: string;
  /** Its title as a sub-page of the phone's sheet (a section under the ⋯, `sheetPages`): the ⋯ item's words. */
  page?: string;
  icon: ComponentType<{ className?: string }>;
  /** Its body with the running phone: it follows every report, and only the section shown has one. */
  Body: (p: { phone: PhoneSession }) => ReactNode;
}

/** The sections in menu order, the developer's last (`sectionsShown`). */
export const SECTIONS: readonly Section[] = [
  { id: "actions", words: "Actions", short: "Actions", icon: ZapIcon, Body: ActionsTab },
  { id: "files", words: "Phone content", short: "Content", icon: FolderIcon, Body: FilesTab },
  { id: "config", words: "Configuration", short: "Config", icon: SlidersHorizontalIcon, Body: ConfigTab },
  { id: "keyboard", words: "Keyboard", short: "Keys", page: "Keyboard map", icon: KeyboardIcon, Body: KeyboardTab },
  { id: "snapshots", words: "Snapshots", short: "Snaps", icon: HistoryIcon, Body: SnapshotsTab },
  { id: "status", words: "Status", short: "Status", icon: ActivityIcon, Body: StatusTab },
  { id: "logs", words: "Logs", short: "Logs", icon: ScrollTextIcon, Body: LogsTab },
  { id: "developer", words: "Developer", short: "Dev", icon: WrenchIcon, Body: DeveloperTab },
];

/** Every combination once, so the list a view reads keeps its identity. */
const SHOWN = new Map(
  [true, false].flatMap((developer) =>
    [true, false].map((files) => {
      const ids = menuSections(developer, files);
      return [`${developer} ${files}`, SECTIONS.filter((s) => ids.includes(s.id))] as const;
    }),
  ),
);

/** The sections the menu has (the store's `menuSections`): the developer's only while developer options are shown, the
 *  phone's files only where they can be read. */
export function sectionsShown(developer: boolean, files: boolean): readonly Section[] {
  return SHOWN.get(`${developer} ${files}`) ?? SECTIONS;
}

/** The most tabs the phone's sheet shows, whatever the pointer: an icon over a whole word each at a phone's width. */
export const TABS_MAX = 5;

/** The sections that are never tabs: the key map, which is a keyboard's, and the developer's. */
const NEVER_TABS: readonly MenuSection[] = ["keyboard", "developer"];

/** The phone sheet's tabs: the first five in menu order (Logs among them only for a phone without files). */
export function sheetTabs(sections: readonly Section[]): readonly Section[] {
  return sections.filter((s) => !NEVER_TABS.includes(s.id)).slice(0, TABS_MAX);
}

/** The sections under the phone sheet's ⋯: every one that is no tab. */
export function sheetPages(sections: readonly Section[]): readonly Section[] {
  const tabs = sheetTabs(sections);
  return sections.filter((s) => !tabs.includes(s));
}

const BY_ID = new Map(SECTIONS.map((s) => [s.id, s]));

export function sectionOf(id: MenuSection): Section {
  const s = BY_ID.get(id);
  if (!s) throw new Error(`no section ${id}`);
  return s;
}
