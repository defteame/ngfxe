// SPDX-License-Identifier: MPL-2.0
// What the card beside the phone says of a file that came from the phone: coming, here, saved, not all of it, or not kept
// because the list is full of uploaded pictures. Nothing is on the PC before the person saves it, and none of the words
// name the way it came.

import { filesSize } from "../files/memoryCard";
import { formatPercent, formatSize } from "@ngfxe/ui-kit/format";
import { kindWords } from "@ngfxe/preview";

import type { ReceivedFile, ReceivedView } from "../../core/types";

/** A file's state in words. */
export interface Came {
  tone: "quiet" | "good" | "bad";
  /** Where it stands; none for a file that is here, whose facts are enough. */
  line?: string;
  /** Its facts. */
  facts: string[];
}

/** The heading over the files that came, in the list. */
export const FROM_THE_PHONE = "Received from the phone";
/** What the menu and the card beside the phone are called: a phone that can send to the PC has one entry for both ways. */
export const queueWords = (came: ReceivedView | null) => (came === null ? "Install queue" : "Send and receive files");
/** Said under that heading while one isn't saved. */
export const KEPT_UNTIL = "Not saved yet: kept here until the phone is stopped.";
/** Asked in the row of a file that isn't saved, before it goes. */
export const DELETE_UNSAVED = "Delete without saving?";
/** How a file gets here: `pc` is what the phone calls this PC, on the phones and the ways that ask where to. */
export const howItComes = (pc: string) =>
  `To get a file from the phone, choose Send there. If the phone asks where to, pick “${pc}”.`;

/** A file that can be saved. */
export const isHere = (f: ReceivedFile) => f.stage.stage === "here";

export const nameOfCame = (f: ReceivedFile) =>
  f.stage.stage === "not_kept" && f.stage.files > 1
    ? `${String(f.stage.files)} pictures`
    : (f.name ?? "A file without a name");

/** The share here, percent; null where the phone didn't say how long it is. */
export function camePercent(f: ReceivedFile): number | null {
  const s = f.stage;
  if (s.stage !== "coming" || s.total === undefined || s.total <= 0) return null;
  return Math.floor((Math.min(s.done, s.total) * 100) / s.total);
}

export function came(f: ReceivedFile, saved: boolean): Came {
  const s = f.stage;
  switch (s.stage) {
    case "coming": {
      const p = camePercent(f);
      const of =
        s.total === undefined ? `${formatSize(s.done)} so far` : `${formatSize(s.done)} of ${formatSize(s.total)}`;
      return { tone: "quiet", line: p === null ? "Coming…" : `Coming… ${formatPercent(p)}`, facts: [of] };
    }
    case "broken":
      return { tone: "bad", line: "Not all of it came. Send it again on the phone.", facts: [] };
    case "not_kept": {
      const line = "Not kept: this list is full. Remove some files here, then send it again on the phone.";
      return { tone: "bad", line, facts: [] };
    }
    case "here":
      // its button says Save again: the row has no room for the kind beside it
      return saved
        ? { tone: "good", line: "Saved", facts: [filesSize(f.size)] }
        : { tone: "quiet", facts: [kindWords(f.kind), filesSize(f.size)] };
  }
}
