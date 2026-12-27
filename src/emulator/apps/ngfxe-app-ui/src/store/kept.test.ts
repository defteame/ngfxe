// SPDX-License-Identifier: MPL-2.0
// What an export takes of the lists a phone keeps in its files, and which of them it says could not be read.
import { describe, expect, it } from "vitest";

import type { FilesView, Personal, PersonalKept, PersonalList } from "../core/types";
import { keptData } from "./kept";

const NONE: Personal = { contacts: null, messages: null, calendar: null, calls: null };

const kept = (list: PersonalList, found: Partial<Personal>, lost = 0): PersonalKept => ({
  row: { list, state: "ready", done: 0, total: 0 },
  found: { list, found: { ...NONE, ...found }, lost },
});

const view = (personal: PersonalKept[]): FilesView => ({
  key: "",
  state: "ready",
  source: "session",
  prebuilt: true,
  files: [],
  personal,
});

describe("the lists in a phone's files, for an export", () => {
  const notes = { events: [], todos: [], notes: [{ location: 1, text: "Milk" }] };
  const all = view([
    { row: { list: "contacts", state: "failed", done: 0, total: 0, why: "It can't be read." } },
    kept("messages", { messages: [] }, 2),
    kept("calendar", { calendar: notes }, 1),
    kept("calls", { calls: [] }),
  ]);

  it("say which could not be read, and of which nothing could, whether they were asked for or not", () => {
    expect(keptData(all, ["calendar"])).toEqual({
      found: { ...NONE, calendar: notes },
      lost: 1,
      unread: ["contacts", "messages", "calendar"],
    });
  });

  it("don't say it of one with entries that was not asked for, nor of an empty one", () => {
    expect(keptData(all, []).unread).toEqual(["contacts", "messages"]);
    expect(keptData(view([]), []).unread).toEqual(["contacts", "messages", "calendar", "calls"]);
  });

  it("are no export where one that was asked for is not there", () => {
    expect(() => keptData(all, ["contacts"])).toThrow("Contacts could not be read.");
  });
});
