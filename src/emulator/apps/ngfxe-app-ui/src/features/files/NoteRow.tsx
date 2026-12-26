// SPDX-License-Identifier: MPL-2.0
// A note of the phone's: its words.

import { StickyNoteIcon } from "lucide-react";

import type { Calendar } from "../../core/types";
import { EntryRow } from "./EntryRow";

/** A note: its words. */
export function NoteRow({ note: n }: { note: Calendar["notes"][number] }) {
  return <EntryRow icon={StickyNoteIcon} text={n.text} />;
}
