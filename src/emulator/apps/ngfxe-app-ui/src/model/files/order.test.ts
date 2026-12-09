// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import type { PhoneFile } from "../../core/types";
import { ALL_FILES, listAt, type Place } from "./listing";
import { DEFAULT_SORT, nameMatches, shownOf, sortedBy, sortsAt, type Sort } from "./order";

const file = (name: string, f: Partial<PhoneFile> = {}): PhoneFile => ({
  id: name,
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

const ALL = [
  file("Image10.jpg", { size: 30, time: "2004-12-02T10:00:00" }),
  file("image2.jpg", { size: 20, time: "2004-12-03T10:00:00" }),
  file("Été à Nice.gif", { size: 40, kind: "gif" }),
  file("readme.txt", { size: 5, kind: "text", group: "other", folder: [], time: "2004-12-01T10:00:00" }),
];
const PHOTOS: Place = { at: "group", group: "photos" };
const by = (s: Sort["by"], back = false): Sort => ({ by: s, back });
const shown = (place: Place, sort: Sort, words = "") => shownOf(listAt(ALL, place), place, words, sort);
const namesOf = (place: Place, sort: Sort, words = "") => shown(place, sort, words).files.map((f) => f.name);

describe("the order of a list", () => {
  it("is its own until another is chosen, and that again", () => {
    expect(namesOf(PHOTOS, DEFAULT_SORT)).toEqual(listAt(ALL, PHOTOS).files.map((f) => f.name));
    expect([sortedBy(by("name"), "default"), sortedBy(DEFAULT_SORT, "default")]).toEqual([DEFAULT_SORT, DEFAULT_SORT]);
  });

  it("counts as people do, and turns round where it is chosen again", () => {
    expect(namesOf(PHOTOS, by("name"))).toEqual(["Été à Nice.gif", "image2.jpg", "Image10.jpg"]);
    const again = sortedBy(by("name"), "name");
    expect(namesOf(PHOTOS, again)).toEqual(["Image10.jpg", "image2.jpg", "Été à Nice.gif"]);
    expect([sortedBy(again, "name"), sortedBy(again, "size")]).toEqual([by("name"), by("size")]);
  });

  it("has the newest and the largest first, what has no date last either way", () => {
    expect(namesOf(PHOTOS, by("date"))).toEqual(["image2.jpg", "Image10.jpg", "Été à Nice.gif"]);
    expect(namesOf(PHOTOS, by("date", true))).toEqual(["Image10.jpg", "image2.jpg", "Été à Nice.gif"]);
    expect(namesOf(PHOTOS, by("size"))).toEqual(["Été à Nice.gif", "Image10.jpg", "image2.jpg"]);
  });

  it("is by kind where every kind stands together, the folders over the files", () => {
    expect([sortsAt(ALL_FILES).includes("kind"), sortsAt(PHOTOS).includes("kind")]).toEqual([true, false]);
    // chosen in a folder, it leaves a kind's list as it is
    expect(namesOf(PHOTOS, by("kind"))).toEqual(namesOf(PHOTOS, DEFAULT_SORT));
    const two = [...ALL, file("a", { folder: ["Applications", "B"], size: 99 })];
    const at = (sort: Sort) => shownOf(listAt(two, ALL_FILES), ALL_FILES, "", sort).folders.map((f) => f.name);
    expect([at(by("name")), at(by("name", true)), at(by("size"))]).toEqual([
      ["Applications", "Gallery"],
      ["Gallery", "Applications"],
      ["Applications", "Gallery"],
    ]);
  });
});

describe("a search", () => {
  it("finds any part of a name, whatever its case and accents, words in any order", () => {
    expect(["ete", "NICE", "nice ÉT", "nice jpg"].map((w) => nameMatches("Été à Nice.gif", w))).toEqual([
      true,
      true,
      true,
      false,
    ]);
    expect(nameMatches("Image1.jpg", "  image  ")).toBe(true);
  });

  it("looks through everything below the place, in the order chosen, and is what is saved", () => {
    const l = shown(ALL_FILES, by("name"), "m");
    expect([l.folders, l.files.map((f) => f.name)]).toEqual([[], ["image2.jpg", "Image10.jpg", "readme.txt"]]);
    expect(l.within).toEqual(l.files);
    expect(namesOf(PHOTOS, DEFAULT_SORT, "readme")).toEqual([]);
  });
});
