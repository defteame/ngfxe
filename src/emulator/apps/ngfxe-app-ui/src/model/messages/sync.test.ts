// SPDX-License-Identifier: MPL-2.0
// Synchronisation's words: what it changed, on either side, and why it stopped.

import { describe, expect, it } from "vitest";

import type { SyncCounts } from "../../core/types";
import { changesWords, hasSync, syncLine, syncRefusedWhy, syncUnsure, syncUnsureSend, syncUnsureWhy } from "./sync";

const counts = (store: SyncCounts["store"], some: Partial<SyncCounts>): SyncCounts => ({
  store,
  added: 0,
  changed: 0,
  deleted: 0,
  sent: 0,
  refused: 0,
  ...some,
});

describe("synchronisation's words", () => {
  it("name what may be at the phone, one or more", () => {
    expect([syncUnsure(1), syncUnsureSend(1)]).toEqual(["Not certain whether this is on the phone", "Send it anyway"]);
    expect([syncUnsure(2), syncUnsureSend(2)]).toEqual([
      "Not certain whether these are on the phone",
      "Send them anyway",
    ]);
    expect(syncUnsureWhy(1)).toContain("if it is missing there, send it.");
    expect(syncUnsureWhy(3)).toContain("if they are missing there, send them.");
    expect([syncRefusedWhy(1), syncRefusedWhy(2)].map((t) => t.split(",")[0])).toEqual([
      "It is not on the phone",
      "They are not on the phone",
    ]);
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
    expect(changesWords([counts("contacts", {})])).toBe("");
  });

  it("say how the last one stands", () => {
    expect(syncLine("none", [], null)).toBeNull();
    expect(syncLine("running", [], null)?.text).toBe("The phone is synchronising…");
    expect(syncLine("running", [counts("contacts", {}), counts("calendar", {})], null)?.text).toBe(
      "The phone is synchronising its contacts and calendar…",
    );
    const three = [counts("contacts", {}), counts("calendar", {}), counts("notes", {})];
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

  it("are for a phone with a Sync program", () => {
    const of = (sync: "no" | "sent") => hasSync({ abilities: { sync } as never });
    expect([of("no"), of("sent")]).toEqual([false, true]);
  });
});
