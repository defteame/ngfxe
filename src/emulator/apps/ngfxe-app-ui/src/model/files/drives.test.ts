// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import type { FilesView, PhoneFile } from "../../core/types";
import {
  allIn,
  bare,
  byLetter,
  driveAt,
  driveName,
  driveOf,
  driveRows,
  type DriveLists,
  drivesRead,
  filesOnDrives,
  foldersOnDrives,
  overAt,
  takesFiles,
} from "./drives";
import { drivesTally, fileSystemName } from "./fileSystem";
import { ALL_FILES, folderAt, isPrebuilt, listAt, placeName, tally } from "./listing";

/** A Series 60 phone's drives by name. */
const DRIVES = { phone: "Phone memory (C:)", card: "Memory card (E:)", built_in: "Built-in files (Z:)" };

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
    { drive: "phone", letter: "C", files: 1, bytes: 7, list: "c1" },
    { drive: "card", letter: "E", files: 1, bytes: 10, list: "e1" },
    { drive: "built_in", letter: "Z", files: 2, bytes: 30, list: "z1" },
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

  it("are counted as All files shows them, without what came with the phone once the ROM's list tells it", () => {
    // one that came with the phone in its memory, and one of the ROM's: the listing has both
    const own: PhoneFile = { ...photo, id: "2-bb", size: 7, marks: ["prebuilt"], folder: ["Phone memory"] };
    const now: FilesView = { ...view, files: [photo, own, { ...own, id: "3-cc", size: 10 }] };
    expect(drivesTally(now, {}, true)).toEqual({ files: 4, bytes: 47 });
    expect(drivesTally(now, {}, false)).toBeNull();
    const { built_in } = lists;
    const without = drivesTally(now, built_in === undefined ? {} : { built_in }, false);
    expect(without).toEqual({ files: 1, bytes: 10 });
    expect(without).toEqual(tally(filesOnDrives(now, lists).filter((f) => !isPrebuilt(f))));
    expect(drivesTally(view, {}, false)).toEqual({ files: 2, bytes: 17 });
  });

  it("are named in an export by the letters of those it takes", () => {
    const on = (...names: string[]) => ({ ...view, drives: view.drives?.filter((d) => names.includes(d.drive)) ?? [] });
    expect(fileSystemName(view, true)).toBe("File system (C:, E: and Z:)");
    expect(fileSystemName(view, false)).toBe("File system (C: and E:)");
    expect(fileSystemName(on("phone", "built_in"), true)).toBe("File system (C: and Z:)");
    expect(fileSystemName(on("built_in"), true)).toBe("File system (Z:)");
    expect(fileSystemName(on("built_in"), false)).toBe("File system (Z:)");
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

  it("name all there is in a folder for a delete, what the listing leaves out by its folder's entry", () => {
    const images = { path: ["Nokia", "Images"], files: [row("@5-ee", "Sea.jpg", 9)] };
    const small = { path: ["Nokia", "Images", "_PAlbTN"], files: [row("@6-ff", "Sea.jpg_0", 3)] };
    const beside = { path: ["Nokia", "Images 2"], files: [row("@7-aa", "Sky.jpg", 4)] };
    const sea: PhoneFile = {
      ...photo,
      id: "5-ee",
      name: "Sea.jpg",
      size: 9,
      folder: ["Images"],
      held: { folder: ["Nokia", "Images"], name: "Sea.jpg", size: 9, time: "2004-12-05T10:00:00" },
    };
    const own = { path: ["Nokia", "Images"], words: "Images" };
    const now: FilesView = { ...view, files: [sea], folders: [{ folder: ["Images"], held: own, stays: true }] };
    const c: DriveLists = {
      ...lists,
      phone: { id: "c1", list: { drive: "phone", folders: [images, small, beside] } },
    };
    const folder = takesFiles(folderAt(foldersOnDrives(now, c), at(DRIVES.phone, "Nokia", "Images")));
    expect(folder).toEqual({ folder: [DRIVES.phone, "Nokia", "Images"], held: own, stays: true });
    if (folder === null) return;
    const all = allIn(now, c, folder);
    expect(all.files.map((f) => f.held)).toEqual([
      sea.held,
      { folder: ["Nokia", "Images", "_PAlbTN"], name: "Sea.jpg_0", size: 3 },
    ]);
    expect(all.folders.map((f) => f.held.path)).toEqual([images.path, small.path]);
  });

  it("of a phone without them are told by the folders' own names, the card's apart", () => {
    const of = (name: string, folder: string[], card?: true): PhoneFile => ({
      ...photo,
      id: name,
      name,
      held: { folder, name, ...(card ? { card } : {}) },
    });
    const at = (path: string[], card?: true) => ({
      folder: path,
      held: { path, words: path.join(" › "), ...(card ? { card } : {}) },
    });
    const trip = ["predefgallery", "predefphotos", "Trip"];
    const { drives, ...flat } = view;
    expect(drives).toBeDefined();
    const { held, ...half } = of("Half.jpg", trip);
    expect(held).toBeDefined();
    const now: FilesView = {
      ...flat,
      files: [
        of("Hill.jpg", trip),
        of("Lake.jpg", [...trip, "Day 2"]),
        of("Sky.jpg", trip.slice(0, 2)),
        of("Card.jpg", trip, true),
        half,
      ],
      folders: [
        at(trip.slice(0, 2)),
        at(trip),
        at([...trip, "Day 2"]),
        at([...trip.slice(0, 2), "Trip 2"]),
        at(trip, true),
      ],
    };
    const all = allIn(now, {}, at(trip));
    expect(all.files.map((f) => f.name)).toEqual(["Hill.jpg", "Lake.jpg"]);
    expect(all.folders.map((f) => f.held.path)).toEqual([trip, [...trip, "Day 2"]]);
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
    expect(
      drivesRead({ ...view, drives: [{ drive: "phone", letter: "C", files: 2, bytes: 9, list: "c2" }] }, lists),
    ).toBe(true);
    expect(drivesRead(view, { phone: lists.phone, card: lists.card } as DriveLists)).toBe(false);
  });

  it("names a drive with the letter the phone has for it", () => {
    const d = driveName({ drive: "card", letter: "D" });
    expect([d, driveOf(d), driveOf("Memory card (D)"), driveOf("Images"), driveOf(undefined)]).toEqual([
      "Memory card (D:)",
      "card",
      null,
      null,
      null,
    ]);
    const other: FilesView = { ...view, drives: [{ drive: "card", letter: "D", files: 1, bytes: 10, list: "e1" }] };
    expect(filesOnDrives(other, lists).map((f) => f.folder)).toEqual([[d, "Images"]]);
    expect(byLetter([d, "Images"])).toBe("D: › Images");
  });
});
