// SPDX-License-Identifier: MPL-2.0
// Stop's choices for the phone as it is, each with its title and one line saying what is kept. Pure: the phone's facts
// in, the rows out, in the order the dialog shows them and the keyboard walks them: the recommended one first (the
// default, where the focus starts), the one that keeps nothing last and apart. Of a phone whose files are gone the first
// is no way to stop but what keeps the phone, its export; it runs on meanwhile.

import { EXPORT_INSTANCE } from "../../model/files/words";

export type StopChoice = "export" | "off" | "now" | "snapshot" | "delete";

export interface StopFacts {
  /** The phone keeps its memory when it stops (its configuration's *Memory*). */
  keeps: boolean;
  /** It is switched on (its firmware runs). */
  powered: boolean;
  /** It isn't being saved now, though it keeps its memory: its writes are `refused` (or not answered), or its files are
   *  `gone`, deleted by the browser. */
  unsaved: false | "refused" | "gone";
  /** A snapshot comes as a download too (a browser). */
  downloads: boolean;
  /** Its face has a power key (its firmware can be asked to shut down). */
  powerKey: boolean;
  /** It is a saved phone instance (a folder that can be deleted), not a flash image run as it is. */
  instance: boolean;
}

export interface StopRow {
  choice: StopChoice;
  title: string;
  /** What happens and what is kept, in one line. */
  words: string;
  /** The dialog's default: first, marked, where the focus starts. */
  recommended: boolean;
  /** It cannot be undone: red, apart from the others, last. */
  destructive: boolean;
}

/** The dialog's rows for a phone. */
export function stopRows(f: StopFacts): StopRow[] {
  const rows: StopRow[] = [];
  if (f.keeps && f.unsaved === "gone") {
    // a snapshot keeps nothing of it, since what it goes with is gone: the running phone's own export does
    return [
      {
        choice: "export",
        title: `${EXPORT_INSTANCE}…`,
        words: "Downloads the phone as it is now, to import later.",
        recommended: true,
        destructive: false,
      },
      {
        choice: "now",
        title: "Stop without saving",
        words: "What isn't exported is lost.",
        recommended: false,
        destructive: false,
      },
    ];
  }
  // a memory that nothing takes: a snapshot is all that can keep something, and stopping without one is said as that
  const lost = f.keeps && f.unsaved !== false;
  if (lost) {
    rows.push({
      choice: "snapshot",
      title: "Save snapshot and stop",
      words: f.downloads
        ? "Downloads a snapshot of this moment, then stops."
        : "Saves a snapshot of this moment if it can, then stops.",
      recommended: true,
      destructive: false,
    });
  }
  // the firmware's own shutdown: where something runs, a key asks it, and a memory keeps what it writes on its way
  const off = f.keeps && !lost && f.powered && f.powerKey;
  if (off) {
    rows.push({
      choice: "off",
      title: "Switch off and stop",
      words: "Shuts down first; everything saved is kept.",
      recommended: true,
      destructive: false,
    });
  }
  rows.push({
    choice: "now",
    title: lost ? "Stop without saving" : "Stop now",
    words: lost
      ? "Everything that isn't saved is lost."
      : !f.keeps
        ? "Everything since it started is lost; snapshots stay."
        : f.powered
          ? "What it saved stays; anything open is lost."
          : "Nothing is lost.",
    recommended: !off && !lost,
    destructive: false,
  });
  if (!lost) {
    rows.push({
      choice: "snapshot",
      title: "Save snapshot and stop",
      words: f.powered ? "Saves this moment, then stops." : "Saves a snapshot, then stops.",
      recommended: false,
      destructive: false,
    });
  }
  if (f.instance) {
    rows.push({
      choice: "delete",
      title: "Stop and delete this phone instance",
      words: "Deletes it and everything in it; can't be undone. Its flash image stays.",
      recommended: false,
      destructive: true,
    });
  }
  return rows;
}

/** How long after the dialog shows its destructive choice takes no click, ms: a click on its way to something else (the
 *  phone's keys) when the dialog came under it deletes nothing. */
export const STOP_ARM_MS = 600;
