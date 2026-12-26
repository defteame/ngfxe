// SPDX-License-Identifier: MPL-2.0
// The operator's Sync service in the page's words: what *Synchronisation…* holds and what the phone needs for it, how
// the phone's synchronisation goes, and at its end what changed.

import { SYNC_FILES_MAX } from "@ngfxe/core";

import type { Face, SyncCounts, SyncKept, SyncStage } from "../../core/types";

export { SYNC_FILES_MAX };

/** The menus' command, and its dialog's name. */
export const SYNC = "Synchronisation…";
export const SYNC_TITLE = "Synchronisation";

/** Atop the dialog: whose the lists are, and what the phone does with them. */
export const SYNC_HOLDS =
  "The phone's Sync program keeps its contacts and calendar the same as these. They are inside ngfxe and reach nobody else.";

/** After it: this, then the link that has the phone's settings sent. */
export const SYNC_SETTINGS_IF = "If the phone has no Sync settings yet,";
export const SYNC_SETTINGS_SEND = "send them first";

/** In place of the lists while there are none. */
export const SYNC_EMPTY =
  "Nothing here yet. Add contacts and calendar files, or synchronise the phone to have its own here.";

/** Above the names of the entries that went to the phone when the synchronisation stopped, for `n` of them. */
export const syncUnsure = (n: number): string =>
  n === 1 ? "Not certain whether this is on the phone" : "Not certain whether these are on the phone";

/** Under the names: what to do about it, and the button that does it. */
export const syncUnsureWhy = (n: number): string =>
  n === 1
    ? "The phone may have it from a synchronisation that stopped. Look on the phone: if it is missing there, send it."
    : "The phone may have them from a synchronisation that stopped. Look on the phone: if they are missing there, send them.";
export const syncUnsureSend = (n: number): string => (n === 1 ? "Send it anyway" : "Send them anyway");

/** Above the names of the entries the phone did not take, and under them. */
export const SYNC_REFUSED = "Not taken by the phone";
export const syncRefusedWhy = (n: number): string =>
  n === 1
    ? "It is not on the phone, or not as it is here. Synchronise once more; if it is still named then, put it right on the phone by hand."
    : "They are not on the phone, or not as they are here. Synchronise once more; put right on the phone by hand those still named then.";

/** After a phone went off in the middle of one: its own part of the list may not be whole. */
export const SYNC_SHORT =
  "The phone went off in the middle of a synchronisation and no longer knows which of its contacts are new, changed or deleted. Each comes here once it is changed on the phone again.";

/** The files a person adds. */
export const SYNC_ACCEPT = ".vcf,.vcs,.ics,text/vcard,text/x-vcard,text/calendar,text/x-vcalendar";

/** How many rows each list shows before *Show all*, and how many it may have without one. */
export const SYNC_FIRST = 5;
export const SYNC_FEW = 8;

/** Whether the phone has a Sync program that takes its settings from the operator, by its face. */
export function hasSync(face: Pick<Face, "abilities">): boolean {
  return face.abilities.sync !== "no";
}

/** Whether the service keeps nothing. */
export function keepsNothing(k: SyncKept): boolean {
  const { events, todos, notes } = k.calendar;
  return k.contacts.length + events.length + todos.length + notes.length === 0;
}

/** How the last synchronisation went, for its line: its tone, and its words. */
export interface SyncLine {
  tone: "running" | "done" | "stopped";
  text: string;
}

/** What a store's entries are called: one, and more. */
const NOUN: Record<SyncCounts["store"], readonly [string, string]> = {
  contacts: ["contact", "contacts"],
  calendar: ["calendar entry", "calendar entries"],
  notes: ["note", "notes"],
};

function counted(store: SyncCounts["store"], n: number): string {
  return `${n} ${NOUN[store][n === 1 ? 0 : 1]}`;
}

/** `contacts, calendar and notes`. */
function listed(all: readonly string[]): string {
  return all.length < 2 ? all.join("") : `${all.slice(0, -1).join(", ")} and ${all[all.length - 1] ?? ""}`;
}

/** `2 contacts added, 1 changed`: what the phone did to one store; nothing where it did nothing. */
function fromPhone(c: SyncCounts): string | null {
  const did = (
    [
      [c.added, "added"],
      [c.changed, "changed"],
      [c.deleted, "deleted"],
    ] as const
  ).filter(([n]) => n > 0);
  if (did.length === 0) return null;
  // the entries named once, with the first number
  return did.map(([n, verb], k) => `${k === 0 ? counted(c.store, n) : n} ${verb}`).join(", ");
}

/** What a synchronisation changed: here, on the phone, and what the phone did not take. Empty where nothing did. */
export function changesWords(counts: readonly SyncCounts[]): string {
  const here = counts.map(fromPhone).filter((x) => x !== null);
  const there = counts.filter((c) => c.sent > 0).map((c) => counted(c.store, c.sent));
  const refused = counts.filter((c) => c.refused > 0).map((c) => counted(c.store, c.refused));
  return [
    here.length === 0 ? null : `From the phone: ${here.join("; ")}.`,
    there.length === 0 ? null : `To the phone: ${there.join(", ")}.`,
    refused.length === 0 ? null : `The phone did not take ${listed(refused)}.`,
  ]
    .filter((x) => x !== null)
    .join(" ");
}

/** The line about the last synchronisation, `at` its end's time of day where the page saw it; none before the first. */
export function syncLine(stage: SyncStage, counts: readonly SyncCounts[], at: string | null): SyncLine | null {
  switch (stage) {
    case "none":
      return null;
    case "running": {
      const what = counts.map((c) => c.store);
      return {
        tone: "running",
        text: what.length === 0 ? "The phone is synchronising…" : `The phone is synchronising its ${listed(what)}…`,
      };
    }
    case "done": {
      const changed = changesWords(counts);
      return {
        tone: "done",
        text: `Synchronised${at === null ? "" : ` at ${at}`}. ${changed === "" ? "Nothing had changed." : changed}`,
      };
    }
    case "ended":
    case "silent": {
      const why =
        stage === "ended"
          ? "The phone stopped before the end. If nobody cancelled it there, its screen says why."
          : "The phone has not answered for two minutes. Look at its screen, then synchronise again.";
      const changed = changesWords(counts);
      return { tone: "stopped", text: changed === "" ? why : `${why} ${changed}` };
    }
  }
}
