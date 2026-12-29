// SPDX-License-Identifier: MPL-2.0
// Whether the phone has a program that was sent to it (`./listed.ts`).

import { describe, expect, it } from "vitest";

import type { DriveList, FilesView, ItemView, PhoneApp } from "../../core/types";
import type { DriveLists } from "../files/drives";
import { arrived, programs } from "./listed";

const app = (id: string, name: string, over: Partial<PhoneApp> = {}): PhoneApp => ({
  id,
  name,
  files: [id],
  size: 100,
  marks: [],
  crc: 1,
  ...over,
});
const listing = (over: Partial<FilesView> = {}): FilesView => ({
  key: "",
  state: "ready",
  source: "session",
  prebuilt: true,
  files: [],
  ...over,
});
const sis = (name: string, crc = 1) => ({ id: name, name, size: 200, kind: "unknown" as const, crc });
/** The phone's own drive with these installation files. */
function lists(...files: ReturnType<typeof sis>[]): DriveLists {
  const list: DriveList = {
    drive: "phone",
    folders: [
      { path: ["System", "Install"], files },
      { path: ["Nokia", "Installs"], files: [sis("Handed over.sis")] },
    ],
  };
  return { phone: { id: "1", list } };
}
const DRIVES: Partial<FilesView> = {
  drives: [
    { drive: "phone", letter: "C", files: 3, bytes: 600, list: "1" },
    { drive: "built_in", letter: "Z", files: 900, bytes: 9000, list: "2" },
  ],
};
const item = (id: number, title: string, file: string): ItemView => ({
  id,
  files: [file],
  title,
  kind: "a program",
  bytes: 1,
  routes: [],
  route: null,
  stage: { stage: "sent", ask: { what: "inbox" }, late: false },
  warnings: [],
});
const marks = (view: FilesView, l: DriveLists = {}) => new Set((programs(view, l) ?? []).map((p) => p.mark));

describe("the phone's own programs", () => {
  it("are not known while its files are read, or a drive of its own isn't", () => {
    expect(programs(null, {})).toBeNull();
    expect(programs(listing({ state: "reading" }), {})).toBeNull();
    expect(programs(listing(DRIVES), {})).toBeNull();
    expect(programs(listing(DRIVES), lists())).toEqual([]);
  });

  it("have a sent Java app once it is written, by its name", () => {
    const before = marks(listing({ apps: [app("a", "Chess")] }));
    const now = (over: Partial<PhoneApp> = {}) =>
      programs(listing({ apps: [app("a", "Chess"), app("b", "Bomber 2", over)] }), {}) ?? [];
    const sent = [item(1, "Snake", "snake.jar"), item(2, "BOMBER 2", "bomber.jar")];
    expect(arrived(sent, before, now({ marks: ["being-written"] }))).toEqual([]);
    expect(arrived(sent, before, now()).map((a) => a.item)).toEqual([2]);
  });

  it("have one that was there before once it is installed again, not once it was played", () => {
    const before = marks(listing({ apps: [app("a", "Chess", { size: 100, crc: 7 })] }));
    const sent = [item(1, "Chess", "chess.jar")];
    const now = (over: Partial<PhoneApp>) =>
      programs(listing({ apps: [app("a", "Chess", { crc: 7, ...over })] }), {}) ?? [];
    expect(arrived(sent, before, now({ size: 900 }))).toEqual([]);
    expect(arrived(sent, before, now({ time: "2004-05-01T10:00:00" })).map((a) => a.item)).toEqual([1]);
  });

  it("have a Symbian app by its installation file, whatever that is called, not by the file handed over", () => {
    const view = listing(DRIVES);
    const before = marks(view, lists(sis("Camera.sis")));
    const sent = [item(1, "FExplorer", "fexplorer_1.15.sis"), item(2, "Chess", "chess.jar")];
    expect(arrived(sent, before, programs(view, lists(sis("Camera.sis"))) ?? [])).toEqual([]);
    const now = programs(view, lists(sis("Camera.sis"), sis("FExpl.sis"))) ?? [];
    expect(arrived(sent, before, now).map((a) => a.item)).toEqual([1]);
    // two of a kind and neither name: which of them it is can't be told
    expect(arrived([...sent, item(3, "Agile", "agile.sis")], before, now)).toEqual([]);
  });
});
