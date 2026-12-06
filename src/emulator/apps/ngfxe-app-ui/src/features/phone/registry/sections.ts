// SPDX-License-Identifier: MPL-2.0
// The running phone's sections, one registration each (`docs/architecture/ui.md#how-to-add`): name, icon and body, in
// menu order, the developer's last and only while developer options are shown (`sectionsShown`). Every placement reads
// this list alone (the desktop's rail and panel, the phone's sheet and tabs, the palette's *Menu: …*, the status bar's
// meters), so a section added here is in all of them. Under a finger alone the phone's sheet puts Keyboard under its ⋯
// (*Keyboard map*), not as a tab (`sheetTabs`): the key map is a keyboard's, and the other five share the strip.
//
// The sections: Actions (Pause and speed, power, connectors, keys the face has no place for, screenshot and files, the
// network's messages and calls, installing), Configuration, Keyboard (the phone's keys and the window's shortcuts),
// Snapshots, Status (readouts, camera and microphone, sound), Logs and, while *Show developer options* is on,
// Developer.

import {
  ActivityIcon,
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
  /** Its title as a sub-page of the phone's sheet (a section under the ⋯, `UNDER_MORE`): the ⋯ item's words. */
  page?: string;
  icon: ComponentType<{ className?: string }>;
  /** Its body with the running phone: it follows every report, and only the section shown has one. */
  Body: (p: { phone: PhoneSession }) => ReactNode;
}

/** The sections in menu order, the developer's last (`sectionsShown`). */
export const SECTIONS: readonly Section[] = [
  { id: "actions", words: "Actions", short: "Actions", icon: ZapIcon, Body: ActionsTab },
  { id: "config", words: "Configuration", short: "Config", icon: SlidersHorizontalIcon, Body: ConfigTab },
  { id: "keyboard", words: "Keyboard", short: "Keys", page: "Keyboard map", icon: KeyboardIcon, Body: KeyboardTab },
  { id: "snapshots", words: "Snapshots", short: "Snaps", icon: HistoryIcon, Body: SnapshotsTab },
  { id: "status", words: "Status", short: "Status", icon: ActivityIcon, Body: StatusTab },
  { id: "logs", words: "Logs", short: "Logs", icon: ScrollTextIcon, Body: LogsTab },
  { id: "developer", words: "Developer", short: "Dev", icon: WrenchIcon, Body: DeveloperTab },
];

const SHOWN: Record<"all" | "everyday", readonly Section[]> = {
  all: SECTIONS,
  everyday: SECTIONS.filter((s) => menuSections(false).includes(s.id)),
};

/** The sections the menu has (the store's `menuSections`), the developer's only while developer options are shown. */
export function sectionsShown(developer: boolean): readonly Section[] {
  return developer ? SHOWN.all : SHOWN.everyday;
}

/** The sections the phone's sheet keeps under its ⋯ rather than as tabs under a finger alone: the key map. */
export const UNDER_MORE: readonly MenuSection[] = ["keyboard"];

/** The phone sheet's tabs: every section shown, except under a finger alone (`fingerOnly`) those under its ⋯. */
export function sheetTabs(sections: readonly Section[], fingerOnly: boolean): readonly Section[] {
  return fingerOnly ? sections.filter((s) => !UNDER_MORE.includes(s.id)) : sections;
}

const BY_ID = new Map(SECTIONS.map((s) => [s.id, s]));

export function sectionOf(id: MenuSection): Section {
  const s = BY_ID.get(id);
  if (!s) throw new Error(`no section ${id}`);
  return s;
}
