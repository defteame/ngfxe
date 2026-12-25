// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import type { FilesView, PhoneFile } from "../../core/types";
import {
  bare,
  byLetter,
  driveAt,
  driveRows,
  DRIVES,
  type DriveLists,
  drivesRead,
  filesOnDrives,
  foldersOnDrives,
  overAt,
  takesFiles,
} from "./drives";
import { ALL_FILES, folderAt, listAt, placeName } from "./listing";

const photo: PhoneFile = {
  id: "1-aa",
  name: "Lake.jpg",
  kind: "jpeg",
  kind_by: "magic",
  size: 10,
  marks: [],
  group: "photos",
  folder: ["Memory card", "Images"],
  crc: 5,
  held: { folder: ["Images"], name: "Lake.jpg", size: 10, card: true },
};
const view: FilesView = {
  key: "",
  state: "ready",
  source: "kept",
  prebuilt: true,
  files: [photo],
  folders: [
    { folder: ["Memory card", "Images"], held: { path: ["Images"], words: "Memory card › Images", card: true } },
  ],
  drives: [
    { drive: "phone", files: 1, bytes: 7, list: "c1" },
    { drive: "card", files: 1, bytes: 10, list: "e1" },
    { drive: "built_in", files: 2, bytes: 30, list: "z1" },
  ],
};
const row = (id: string, name: string, size: number) => ({ id, name, size, kind: "unknown" as const, crc: 1 });
const lists: DriveLists = {
  phone: {
    id: "c1",
    list: {
      drive: "phone",
      folders: [
        { path: [], files: [] },
        { path: ["System"], files: [] },
        { path: ["System", "Data"], files: [row("@2-bb", "Contacts.cdb", 7)] },
        { path: ["System", "Temp"], files: [] },
      ],
    },
  },
  card: {
    id: "e1",
    list: {
      drive: "card",
      folders: [
        { path: [], files: [] },
        { path: ["Images"], files: [{ ...row("@1-aa", "Lake.jpg", 10), kind: "jpeg" }] },
      ],
    },
  },
  built_in: {
    id: "z1",
    list: {
      drive: "built_in",
      folders: [
        { path: [], files: [] },
        { path: ["System"], files: [] },
        { path: ["System", "Libs"], files: [row("@3-cc", "A.dll", 10), row("@4-dd", "B.dll", 20)] },
      ],
    },
  },
};
const files = filesOnDrives(view, lists);
const folders = foldersOnDrives(view, lists);
const at = (...path: string[]) => ({ at: "folder" as const, path });
const listed = (...path: string[]) => {
  const l = listAt(files, at(...path), null, folders, true);
  return [l.folders.map((f) => [f.name, f.files, f.bytes]), l.files.map((f) => f.name)];
};

describe("the drives of a phone in All files", () => {
  it("are its top, each whole, with the folders that hold nothing", () => {
    expect(listed()).toEqual([
      [
        [DRIVES.phone, 1, 7],
        [DRIVES.card, 1, 10],
        [DRIVES.built_in, 2, 30],
      ],
      [],
    ]);
    expect(listed(DRIVES.phone, "System")).toEqual([
      [
        ["Data", 1, 7],
        ["Temp", 0, 0],
      ],
      [],
    ]);
    expect(listed(DRIVES.built_in, "System", "Libs")).toEqual([[], ["A.dll", "B.dll"]]);
  });

  it("show a person's file as the listing knows it, and the system's by its name alone", () => {
    const [contacts, lake, dll] = files;
    expect(contacts).toMatchObject({
      kind_by: "extension",
      group: "other",
      marks: [],
      folder: [DRIVES.phone, "System", "Data"],
    });
    expect(contacts?.held).toBeUndefined();
    expect(lake).toEqual({ ...photo, id: "@1-aa", folder: [DRIVES.card, "Images"] });
    expect(dll?.marks).toEqual(["prebuilt"]);
    expect(files.map(bare)).toEqual([true, false, true, true]);
  });

  it("take files where the card's listing does", () => {
    const into = (...path: string[]) => takesFiles(folderAt(folders, at(...path)));
    expect(into(DRIVES.card, "Images")).toEqual({
      folder: [DRIVES.card, "Images"],
      held: { path: ["Images"], words: "Memory card › Images", card: true },
    });
    expect(into(DRIVES.phone, "System")).toBeNull();
    expect(into(DRIVES.built_in)).toBeNull();
    expect(into()).toBeNull();
  });

  it("name the way to a folder over its own name", () => {
    const deep = at(DRIVES.phone, "System", "Data");
    expect([placeName(deep), overAt(deep), driveAt(deep)]).toEqual(["Data", "Phone memory (C:) › System", "phone"]);
    expect([placeName(at(DRIVES.card)), overAt(at(DRIVES.card))]).toEqual(["Memory card (E:)", ""]);
    expect([overAt(ALL_FILES), driveAt(ALL_FILES)]).toEqual(["", null]);
    expect(overAt(at("Memory card", "Images"))).toBe("");
  });

  it("are named by their letters in the way to a file", () => {
    expect(byLetter([DRIVES.built_in, "System", "Libs"])).toBe("Z: › System › Libs");
    expect([byLetter([DRIVES.card]), byLetter(["System", "Libs"]), byLetter([])]).toEqual(["E:", "System › Libs", ""]);
  });

  it("have their rows before their lists", () => {
    expect(driveRows(view, true)).toEqual(listAt(files, at(), null, folders, true).folders);
    expect(driveRows(view, false).map((d) => d.name)).toEqual([DRIVES.phone, DRIVES.card]);
  });

  it("are read once each has a list, an older one too", () => {
    expect(drivesRead(view, lists)).toBe(true);
    expect(drivesRead({ ...view, drives: [{ drive: "phone", files: 2, bytes: 9, list: "c2" }] }, lists)).toBe(true);
    expect(drivesRead(view, { phone: lists.phone, card: lists.card } as DriveLists)).toBe(false);
  });
});
