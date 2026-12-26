// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import type { PhoneFile } from "../../core/types";
import { hexDump } from "./hex";
import {
  addsAt,
  ALL_FILES,
  exportRows,
  fileMark,
  filtersAt,
  folderFact,
  groupRows,
  KINDS,
  listAt,
  noneAt,
  placeLeft,
  placeName,
  rowAfter,
  stillThere,
  up,
} from "./listing";

let next = 0;
const file = (name: string, f: Partial<PhoneFile> = {}): PhoneFile => ({
  id: `f${String(next++)}`,
  name,
  kind: "jpeg",
  kind_by: "magic",
  size: 10,
  marks: [],
  group: "photos",
  folder: ["Gallery", "Images"],
  crc: 1,
  ...f,
});

const old = file("old.jpg", { time: "2004-01-01T10:00:00", from: "camera" });
const late = file("late.jpg", { time: "2004-12-07T18:03:00", from: "camera" });
const sent = file("sent.jpg", { time: "2004-06-01T10:00:00", from: "received", folder: ["Gallery", "Received files"] });
const undated = file("undated.jpg");
const came = file("came.jpg", { time: "2005-01-01T00:00:00", marks: ["prebuilt"] });
const tone = file("tone.mid", { kind: "midi", group: "sounds", folder: ["Gallery", "Tones"], marks: ["prebuilt"] });
const note = file("note.txt", { kind: "text", group: "other", folder: [] });
const ALL = [came, old, late, sent, undated, tone, note];
const names = (files: readonly PhoneFile[]) => files.map((f) => f.name);

describe("the kinds", () => {
  it("always list what a phone can come to hold, each with how many and how much; music only where there is some", () => {
    expect(groupRows(ALL)).toEqual([
      { group: "photos", files: 5, bytes: 50 },
      { group: "pictures", files: 0, bytes: 0 },
      { group: "sounds", files: 1, bytes: 10 },
      { group: "apps", files: 0, bytes: 0, apps: 0 },
      { group: "themes", files: 0, bytes: 0 },
    ]);
    const music = file("a.mp3", { group: "music" });
    expect(groupRows([music]).map((r) => r.group)).toContain("music");
    // a file an app is installed from is no app
    const jar = file("Game.jar", { kind: "jar", group: "apps", folder: ["Memory card"] });
    expect(groupRows([jar]).at(3)).toEqual({ group: "apps", files: 1, bytes: 10, apps: 0 });
    // a kind with nothing of it shown is still there
    expect(groupRows([music], []).at(3)).toEqual({ group: "music", files: 0, bytes: 0 });
  });

  it("are exported where the phone holds any, counted as the switch stands", () => {
    expect(exportRows(ALL, [], true).map((r) => [r.group, r.files])).toEqual([
      ["photos", 5],
      ["sounds", 1],
      ["other", 1],
    ]);
    expect(exportRows(ALL, [], false).map((r) => [r.group, r.files])).toEqual([
      ["photos", 4],
      ["sounds", 0],
      ["other", 1],
    ]);
  });
});

describe("a place", () => {
  it("lists a kind with the person's own first, the newest at the top, and what came with the phone after", () => {
    const at = { at: "group", group: "photos" } as const;
    expect(names(listAt(ALL, at).files)).toEqual(["late.jpg", "sent.jpg", "old.jpg", "undated.jpg", "came.jpg"]);
    expect(filtersAt(ALL, at)).toEqual(["camera", "received"]);
    expect(names(listAt(ALL, at, "received").files)).toEqual(["sent.jpg"]);
    expect(names(listAt(ALL, at, "received").within)).toEqual(["sent.jpg"]);
  });

  it("offers no filter that would hide nothing", () => {
    expect(filtersAt([old, late], { at: "group", group: "photos" })).toEqual([]);
    expect(filtersAt(ALL, ALL_FILES)).toEqual([]);
  });

  it("goes by the phone's own folders under All files, each with all it holds", () => {
    const top = listAt(ALL, ALL_FILES);
    expect(top.folders).toEqual([{ name: "Gallery", path: ["Gallery"], files: 6, bytes: 60 }]);
    expect(names(top.files)).toEqual(["note.txt"]);
    expect(top.within).toHaveLength(7);
    const gallery = listAt(ALL, { at: "folder", path: ["Gallery"] });
    expect(gallery.folders.map((f) => [f.name, f.files])).toEqual([
      ["Images", 4],
      ["Received files", 1],
      ["Tones", 1],
    ]);
    expect(gallery.files).toEqual([]);
    expect(gallery.within).toHaveLength(6);
  });

  it("goes back a step at a time, named where it stands", () => {
    const deep = { at: "folder", path: ["Gallery", "Images"] } as const;
    expect([placeName(deep), placeName(ALL_FILES), placeName({ at: "group", group: "apps" })]).toEqual([
      "Images",
      "All files",
      "Apps and games",
    ]);
    // a folder on the memory card by its whole path, the card first; the card's own folder by its name
    const card = (...path: string[]) => placeName({ at: "folder", path: ["Memory card", ...path] });
    expect([card(), card("Music files"), card("Music files", "Old")]).toEqual([
      "Memory card",
      "Memory card › Music files",
      "Memory card › Music files › Old",
    ]);
    expect(up(deep)).toEqual({ at: "folder", path: ["Gallery"] });
    expect(up(ALL_FILES)).toEqual(KINDS);
    expect(up(KINDS)).toBeNull();
    expect(noneAt({ at: "group", group: "photos" })).toBe("No photos or videos yet.");
  });

  it("gives way to the folder above where it is gone", () => {
    expect(placeLeft([note, tone], { at: "folder", path: ["Gallery", "Images"] })).toEqual({
      at: "folder",
      path: ["Gallery"],
    });
    expect(placeLeft([note], { at: "folder", path: ["Gallery", "Images"] })).toEqual(ALL_FILES);
  });
});

it("a file's folder is a fact of its row where its name does not say it", () => {
  expect(folderFact(file("Image001.jpg", { folder: ["Gallery", "Images"] }))).toBe("Images");
  expect(folderFact(file("Converter_II.jad", { folder: ["Applications", "converter_ii"] }))).toBeNull();
  expect(folderFact(file("a", { folder: [] }))).toBeNull();
});

describe("where files are added", () => {
  it("is where all begins, at the kinds always listed, and in a folder of the Gallery", () => {
    const music = { folder: ["Gallery", "Music"], held: { path: ["Gallery", "Music"], words: "Gallery › Music" } };
    expect(addsAt(KINDS, null)).toBe(true);
    expect(addsAt({ at: "group", group: "themes" }, null)).toBe(true);
    expect(addsAt({ at: "group", group: "music" }, null)).toBe(false);
    expect([addsAt(ALL_FILES, null), addsAt({ at: "folder", path: music.folder }, music)]).toEqual([false, true]);
    expect(addsAt({ at: "personal", list: "contacts" }, null)).toBe(false);
  });
});

it("the row after deleted ones is the next, or the last left", () => {
  const [a, b, c, d] = [file("a"), file("b"), file("c"), file("d")];
  const after = (...gone: PhoneFile[]) => rowAfter([a, b, c, d], new Set(gone.map(fileMark)));
  expect([after(b), after(a, c), after(d), after(c, d), after(a, b, c, d)]).toEqual([c.id, d.id, c.id, b.id, null]);
});

describe("a choice", () => {
  it("keeps a choice through a new listing, less what is gone", () => {
    const chosen = new Set([old, late].map(fileMark));
    expect(stillThere(chosen, ALL)).toBe(chosen);
    expect([...stillThere(chosen, [late])]).toEqual([fileMark(late)]);
    // the phone gives a deleted file's number to the next, which may have its name too
    expect([...stillThere(chosen, [{ ...old, crc: old.crc + 1 }, late])]).toEqual([fileMark(late)]);
  });
});

describe("a file as hex", () => {
  it("is an offset, sixteen bytes and their characters a line", () => {
    expect(hexDump(new TextEncoder().encode("GIF89a\n0123456789A")).split("\n")).toEqual([
      "0000  47 49 46 38 39 61 0A 30 31 32 33 34 35 36 37 38  GIF89a.012345678",
      "0010  39 41                                            9A",
    ]);
  });
});
