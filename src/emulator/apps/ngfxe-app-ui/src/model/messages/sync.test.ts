// SPDX-License-Identifier: MPL-2.0
// Synchronisation's words: what it changed, on either side, and why it stopped.

import { describe, expect, it } from "vitest";

import type { SyncCounts, SyncStage } from "../../core/types";
import {
  changesWords,
  hasSync,
  lastSync,
  SYNC_OFF,
  SYNC_WAS_OFF,
  syncDeletions,
  syncDeletionsWhy,
  syncFirst,
  syncLine,
  syncRefusedWhy,
  syncUnsure,
  syncUnsureSend,
  syncUnsureWhy,
} from "./sync";

const counts = (store: SyncCounts["store"], some: Partial<SyncCounts>): SyncCounts => ({
  store,
  added: 0,
  changed: 0,
  deleted: 0,
  sent: 0,
  refused: 0,
  deletions: 0,
  ...some,
});

describe("synchronisation's words", () => {
  it("name what may be at the phone, one or more", () => {
    expect([syncUnsure(1), syncUnsureSend(1)]).toEqual([
      "Not certain whether this is on the phone",
      "Send anyway (may double it)",
    ]);
    expect([syncUnsure(2), syncUnsureSend(2)]).toEqual([
      "Not certain whether these are on the phone",
      "Send anyway (may double them)",
    ]);
    expect(syncUnsureWhy(1)).toMatch(/there twice\. If it is missing, press Send anyway and synchronise again\.$/);
    expect(syncUnsureWhy(3)).toMatch(/there twice if sent again\. If they are missing, press Send anyway/);
    expect([syncRefusedWhy(1), syncRefusedWhy(2)].map((t) => t.split(",")[0])).toEqual([
      "It is not on the phone",
      "They are not on the phone",
    ]);
    expect([syncDeletions(1), syncDeletions(2)]).toEqual([
      "Not certain whether this is gone from the phone",
      "Not certain whether these are gone from the phone",
    ]);
    expect(syncDeletionsWhy(1)).toMatch(/Look on the phone: if it is still there, delete it there\.$/);
    expect(syncDeletionsWhy(2)).toMatch(/Look on the phone: if they are still there, delete them there\.$/);
  });

  it("count what the phone did here, what went to it, and what it did not take", () => {
    expect(changesWords([counts("contacts", { added: 2, changed: 1 })])).toBe(
      "From the phone: 2 contacts added, 1 changed.",
    );
    expect(changesWords([counts("contacts", { deleted: 1, sent: 3 }), counts("calendar", { added: 1, sent: 1 })])).toBe(
      "From the phone: 1 contact deleted; 1 calendar entry added. To the phone: 3 contacts, 1 calendar entry.",
    );
    expect(changesWords([counts("contacts", { refused: 1 }), counts("calendar", { refused: 2 })])).toBe(
      "The phone did not take 1 contact and 2 calendar entries.",
    );
    const all = [
      counts("contacts", { refused: 1 }),
      counts("calendar", { refused: 2 }),
      counts("notes", { added: 1, refused: 3 }),
    ];
    expect(changesWords(all)).toBe(
      "From the phone: 1 note added. The phone did not take 1 contact, 2 calendar entries and 3 notes.",
    );
    expect(changesWords([counts("notes", { deletions: 1 })])).toBe("The phone answered with an error to 1 deletion.");
    expect(changesWords([counts("notes", { deletions: 2 }), counts("contacts", { refused: 1, deletions: 1 })])).toBe(
      "The phone did not take 1 contact. The phone answered with an error to 3 deletions.",
    );
    expect(changesWords([counts("contacts", {})])).toBe("");
    // the phone began with its calendar
    expect(changesWords([counts("calendar", { sent: 2 }), counts("contacts", { sent: 1 })])).toBe(
      "To the phone: 1 contact, 2 calendar entries.",
    );
  });

  it("say how the last one stands", () => {
    expect(syncLine("none", [], null)).toBeNull();
    expect(syncLine("running", [], null)?.text).toBe("The phone is synchronising…");
    expect(syncLine("running", [counts("contacts", {}), counts("calendar", {})], null)?.text).toBe(
      "The phone is synchronising its contacts and calendar…",
    );
    const three = [counts("notes", {}), counts("calendar", {}), counts("contacts", {})];
    expect(syncLine("running", three, null)?.text).toBe("The phone is synchronising its contacts, calendar and notes…");
    expect(syncLine("done", [counts("contacts", {})], "16:42")).toEqual({
      tone: "done",
      text: "Synchronised at 16:42. Nothing had changed.",
    });
    expect(syncLine("done", [counts("contacts", { sent: 1 })], null)?.text).toBe(
      "Synchronised. To the phone: 1 contact.",
    );
    const cut = syncLine("silent", [counts("contacts", { added: 1 })], "16:42");
    expect(cut?.tone).toBe("stopped");
    expect(cut?.text).toMatch(/^The phone has not answered for two minutes\..* From the phone: 1 contact added\.$/);
    expect(syncLine("ended", [], null)?.text).toMatch(/^The phone stopped before the end\./);
  });

  it("don't send anyone to the screen of a phone that is off", () => {
    const line = (stage: "running" | "ended" | "silent" | "done", powered: boolean) =>
      lastSync({ stage, counts: [], pc: { stage: "none" }, at: null }, undefined, null, powered)?.text;
    for (const stage of ["running", "ended", "silent"] as const) {
      expect(line(stage, false)).toBe(SYNC_OFF);
      expect(line(stage, true)).not.toBe(SYNC_OFF);
    }
    expect(line("done", false)).toBe(line("done", true));
  });

  it("don't call a phone off that is on again", () => {
    const line = (powered: boolean) =>
      lastSync(
        { stage: "none", counts: [], pc: { stage: "failed", why: SYNC_OFF }, at: null },
        { sync_way: { via: "infrared", before: [] } },
        null,
        powered,
      )?.text;
    expect([line(false), line(true)]).toEqual([SYNC_OFF, SYNC_WAS_OFF]);
  });

  it("ask for a result to be pressed away only on a phone that shows one", () => {
    const line = (sync_quiet?: true) =>
      lastSync(
        { stage: "done", counts: [counts("contacts", { sent: 1 })], pc: { stage: "done" }, at: 1 },
        { sync_way: { via: "usb", before: [] }, ...(sync_quiet === undefined ? {} : { sync_quiet }) },
        "16:42",
        true,
      )?.text;
    expect(line()).toBe(
      "Synchronised at 16:42. To the phone: 1 contact. The phone shows a result: press OK there before the next one.",
    );
    expect(line(true)).toBe("Synchronised at 16:42. To the phone: 1 contact.");
  });

  it("names the link one goes over, the phone's first where nobody chose another", () => {
    const line = (over?: "bluetooth") =>
      lastSync(
        { stage: "none", counts: [], pc: { stage: "running", ...(over === undefined ? {} : { over }) }, at: null },
        { sync_way: { via: "usb", before: [] } },
        null,
        true,
      )?.text;
    expect([line(), line("bluetooth")]).toEqual(["Synchronising over the USB cable…", "Synchronising over Bluetooth…"]);
  });

  it("promises nothing about doubled entries above those the phone may have", () => {
    const line = (stage: SyncStage, why: string | null, powered: boolean, unsure: string[]) =>
      lastSync(
        {
          stage,
          counts: [],
          pc: why === null ? { stage: "none" } : { stage: "failed", why },
          at: null,
          kept: { unsure },
        },
        { sync_way: { via: "usb", before: [] } },
        null,
        powered,
      )?.text;
    const cancelled = "Cancelled. Synchronise again when you like: nothing is doubled.";
    expect(line("ended", null, false, ["Ada"])).toBe("The phone is off. Switch it on, then synchronise again.");
    expect(line("none", SYNC_OFF, true, ["Ada"])).toBe("The phone was off. Synchronise again.");
    expect(line("none", cancelled, true, ["Ada"])).toBe("Cancelled. Synchronise again when you like.");
    expect(line("none", cancelled, true, [])).toBe(cancelled);
    expect(line("none", "The cable was taken out.", true, ["Ada"])).toBe("The cable was taken out.");
  });

  it("say what is done on the phone first, its link's own steps before the clock", () => {
    expect(syncFirst([])).toBe("First set the phone's clock, and leave the phone at its start screen.");
    expect(syncFirst(["Turn on the phone's infrared: Menu › Infrared"])).toBe(
      "First turn on the phone's infrared: Menu › Infrared. Set its clock too, and leave it at its start screen.",
    );
  });

  it("are for a phone with a Sync program", () => {
    const of = (sync: "no" | "sent") => hasSync({ abilities: { sync } as never });
    expect([of("no"), of("sent")]).toEqual([false, true]);
    expect(hasSync({ abilities: { sync: "no" } as never, sync_off: "Why it is left out." })).toBe(true);
  });
});
