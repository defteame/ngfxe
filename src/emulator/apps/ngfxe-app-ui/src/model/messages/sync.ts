// SPDX-License-Identifier: MPL-2.0
// The operator's Sync service in the page's words: what *Synchronisation…* holds and what the phone needs for it, how
// the phone's synchronisation goes, and at its end what changed.

import { SYNC_FILES_MAX } from "@ngfxe/core";

import type { Face, PcSync, SyncCounts, SyncKept, SyncStage, Via } from "../../core/types";

export { SYNC_FILES_MAX };

/** The menus' command, and its dialog's name. */
export const SYNC = "Synchronisation…";
export const SYNC_TITLE = "Synchronisation";

/** Atop the dialog: what SyncML does with the lists, how that differs from copying files, and whose the lists are. */
export const SYNC_HOLDS =
  "SyncML keeps contacts and calendar the same on the phone and in the lists below, entry by entry. It copies no files; those are under Phone content. The lists stay inside ngfxe.";

/** After it: where the phone starts it, by the names the phones' menus give their Sync programs. */
export const SYNC_START = "Start it on the phone: Synchronise, under Synchronisation or Sync in its menu.";

/** Then this, and the link that has the phone's settings sent. */
export const SYNC_SETTINGS_IF = 'If the phone has no Sync settings yet or says "Check sync settings",';
export const SYNC_SETTINGS_SEND = "send them first";

const OVER: Record<Via, string> = {
  cable: "over the cable",
  infrared: "by infrared",
  bluetooth: "over Bluetooth",
  usb: "over the USB cable",
};

/** The button that synchronises the phone with the computer, by its link; `pc`, how the last one went: where the phone needs
 *  a restart first, the button is the person's yes to that. No `via`: the phone synchronises over the network alone. */
export function syncOver(via: Via | undefined, pc: PcSync): string {
  if (pc.stage !== "needs_restart") return synchroniseOver(via);
  return pc.air === true || via === "infrared" ? "Restart the phone" : "Restart and synchronise";
}

/** The button for one of its further links. */
export const synchroniseOver = (via: Via | undefined): string =>
  `Synchronise${via === undefined ? "" : ` ${OVER[via]}`}`;

/** In place of how it went, where the phone is off. */
export const SYNC_OFF = "The phone is off. Switch it on, then synchronise again: nothing is doubled.";

/** The same once it is on again. */
export const SYNC_WAS_OFF = "The phone was off. Synchronise again: nothing is doubled.";

/** After that restart, by infrared. */
export const SYNC_INFRARED_AGAIN = "The phone has restarted. Turn on its infrared, then synchronise.";

/** Under it: what the person does on the phone first, `before` the steps its link needs. */
export function syncFirst(before: readonly string[]): string {
  if (before.length === 0) return "First set the phone's clock, and leave the phone at its start screen.";
  const steps = before.join(". ");
  return `First ${steps.charAt(0).toLowerCase()}${steps.slice(1)}. Set its clock too, and leave it at its start screen.`;
}

/** Behind such a synchronisation's result, but of a phone that shows none: until then the phone takes no other. */
const PRESS_OK = "The phone shows a result: press OK there before the next one.";

/** In place of the lists while there are none. */
export const SYNC_EMPTY =
  "Nothing here yet. Add contacts and calendar files, or synchronise the phone to have its own here.";

/** Above the names of the entries that went to the phone when the synchronisation stopped, for `n` of them. */
export const syncUnsure = (n: number): string =>
  n === 1 ? "Not certain whether this is on the phone" : "Not certain whether these are on the phone";

/** Under the names: what to do about it, by the button that does it, and that button. */
export const syncUnsureWhy = (n: number): string =>
  n === 1
    ? "The phone may have it from a synchronisation that stopped. Look on the phone: if it is there, sending it again puts it there twice. If it is missing, press Send anyway and synchronise again."
    : "The phone may have them from a synchronisation that stopped. Look on the phone: those already there will be there twice if sent again. If they are missing, press Send anyway and synchronise again.";
export const syncUnsureSend = (n: number): string =>
  n === 1 ? "Send anyway (may double it)" : "Send anyway (may double them)";

/** Above the names of the entries the phone did not take, and under them. */
export const SYNC_REFUSED = "Not taken by the phone";
export const syncRefusedWhy = (n: number): string =>
  n === 1
    ? "It is not on the phone, or not as it is here. Synchronise once more. If it is still named here, change it on the phone by hand."
    : "They are not on the phone, or not as they are here. Synchronise once more. If some are still named here, change them on the phone by hand.";

/** Above the names of the entries deleted here that the phone answered with an error, and under them. */
export const syncDeletions = (n: number): string =>
  n === 1 ? "Not certain whether this is gone from the phone" : "Not certain whether these are gone from the phone";
export const syncDeletionsWhy = (n: number): string =>
  n === 1
    ? "The phone answered with an error when it was to be deleted. Look on the phone: if it is still there, delete it there."
    : "The phone answered with an error when they were to be deleted. Look on the phone: if they are still there, delete them there.";

/** After a phone went off in the middle of one: its own part of the list may not be whole. */
export const SYNC_SHORT =
  "The phone went off in the middle of a synchronisation and no longer knows which of its contacts are new, changed or deleted. A new or changed one comes here once it is changed on the phone again. One deleted there stays here.";

/** The files a person adds. */
export const SYNC_ACCEPT = ".vcf,.vcs,.ics,text/vcard,text/x-vcard,text/calendar,text/x-vcalendar";

/** How many rows each list shows before *Show all*, and how many it may have without one. */
export const SYNC_FIRST = 5;
export const SYNC_FEW = 8;

/** Whether the phone synchronises, by its face: with its own Sync program, or with the computer; or the dialog says why
 *  it does not. */
export function hasSync(face: Pick<Face, "abilities" | "sync_way" | "sync_off">): boolean {
  return face.abilities.sync !== "no" || face.sync_way !== undefined || face.sync_off !== undefined;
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

/** The stores as the dialog lists them, whichever the phone began with. */
const ORDER: readonly SyncCounts["store"][] = ["contacts", "calendar", "notes"];
const inOrder = (counts: readonly SyncCounts[]): SyncCounts[] =>
  [...counts].sort((a, b) => ORDER.indexOf(a.store) - ORDER.indexOf(b.store));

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

/** What a synchronisation changed: here, on the phone, what the phone did not take, and the deletions it answered with
 *  an error. Empty where nothing did. */
export function changesWords(all: readonly SyncCounts[]): string {
  const counts = inOrder(all);
  const here = counts.map(fromPhone).filter((x) => x !== null);
  const there = counts.filter((c) => c.sent > 0).map((c) => counted(c.store, c.sent));
  const refused = counts.filter((c) => c.refused > 0).map((c) => counted(c.store, c.refused));
  const deletions = counts.reduce((n, c) => n + c.deletions, 0);
  return [
    here.length === 0 ? null : `From the phone: ${here.join("; ")}.`,
    there.length === 0 ? null : `To the phone: ${there.join(", ")}.`,
    refused.length === 0 ? null : `The phone did not take ${listed(refused)}.`,
    deletions === 0
      ? null
      : `The phone answered with an error to ${deletions} ${deletions === 1 ? "deletion" : "deletions"}.`,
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
      const what = inOrder(counts).map((c) => c.store);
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

/** What a page was told of synchronisations: the last one's, as the Sync service has it, and the one with the computer. */
export interface SyncGoing {
  stage: SyncStage;
  counts: readonly SyncCounts[];
  pc: PcSync;
  /** When the last one ended; null: not known, or what one with the computer changed is still to be told. */
  at: number | null;
  /** The entries the phone may have from one that stopped. */
  kept?: { unsure: readonly string[] };
}

/** How a line ends that asks for another synchronisation. */
const SAFE = ": nothing is doubled.";

/** Such a line where entries the phone may have are listed under it: those can be doubled, sent anyway. */
function besideUnsure(s: SyncGoing, text: string): string {
  return (s.kept?.unsure.length ?? 0) > 0 && text.endsWith(SAFE) ? `${text.slice(0, -SAFE.length)}.` : text;
}

/** Whether the computer is at it, or its turn has not come. */
export const pcGoes = (pc: PcSync): boolean =>
  pc.stage === "waiting" || pc.stage === "running" || pc.stage === "restarting";

/** Whether one is not over yet, the phone's own or one with the computer. */
export function syncGoes(s: SyncGoing): boolean {
  return s.stage === "running" || pcGoes(s.pc) || (s.pc.stage === "done" && s.at === null);
}

/** The line about the last synchronisation, of either kind: the phone's `face` for the computer's link and whether the phone
 *  shows a result; `at` as in `syncLine`; `powered`, whether the phone is on: one that is off has left its own, and its
 *  screen says nothing. */
export function lastSync(
  s: SyncGoing,
  face: Pick<Face, "sync_way" | "sync_quiet"> | undefined,
  at: string | null,
  powered: boolean,
): SyncLine | null {
  const via = s.pc.over ?? face?.sync_way?.via;
  if (s.pc.stage === "failed" || s.pc.stage === "needs_restart") {
    const why = powered && s.pc.why === SYNC_OFF ? SYNC_WAS_OFF : s.pc.why;
    return { tone: "stopped", text: besideUnsure(s, why ?? "The phone was not synchronised.") };
  }
  if (s.pc.stage === "restarting") return { tone: "running", text: "The phone is restarting…" };
  if (s.pc.stage === "waiting") return { tone: "running", text: s.pc.why ?? "Waiting for the phone's link…" };
  if (s.pc.stage === "running" && s.pc.air === true) return { tone: "running", text: "Checking the phone…" };
  if (s.pc.stage !== "none" && syncGoes(s))
    return { tone: "running", text: `Synchronising${via === undefined ? "" : ` ${OVER[via]}`}…` };
  if (!powered && s.stage !== "none" && s.stage !== "done") return { tone: "stopped", text: besideUnsure(s, SYNC_OFF) };
  const line = syncLine(s.stage, s.counts, at);
  const press = s.pc.stage === "done" && line?.tone === "done" && face?.sync_quiet !== true;
  return press ? { ...line, text: `${line.text} ${PRESS_OK}` } : line;
}
