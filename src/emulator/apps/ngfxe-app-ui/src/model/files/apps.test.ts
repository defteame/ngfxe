// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import type { PhoneApp, PhoneFile } from "../../core/types";
import { idsOf, inItsMenuAlone, installerWords, searchedIn, withApps } from "./apps";
import { ALL_FILES, exportRows, groupRows, listAt, rowsOf } from "./listing";
import { DEFAULT_SORT, shownOf } from "./order";

const file = (id: string, f: Partial<PhoneFile> = {}): PhoneFile => ({
  id,
  name: id,
  kind: "jar",
  kind_by: "magic",
  size: 10,
  marks: [],
  group: "apps",
  folder: ["java", "games", "Chess"],
  crc: 7,
  ...f,
});
const app = (name: string, files: string[], a: Partial<PhoneApp> = {}): PhoneApp => ({
  id: files[0] ?? "",
  name,
  files,
  size: 10 * files.length,
  marks: [],
  crc: 7,
  ...a,
});

const HELD = { folder: ["java", "games"], name: "Chess" };
const FILES = [
  file("Chess.jad"),
  file("Chess.jar"),
  file("rms", { kind: "java-data" }),
  file("photo.jpg", { group: "photos", kind: "jpeg" }),
  file("Golf.jar", { marks: ["prebuilt"] }),
];
const APPS = [
  app("Chess Puzzle", ["Chess.jar", "Chess.jad", "rms"], { vendor: "Anna", kind: "game", held: HELD }),
  app("Golf", ["Golf.jar"], { marks: ["prebuilt"], kind: "game" }),
];

describe("a phone's apps", () => {
  it("are a row each in place of their files, with the app's name, size, marks and what it is deleted by", () => {
    const rows = withApps(FILES, APPS);
    expect(rows.map((x) => [x.name, x.size, x.held])).toEqual([
      ["photo.jpg", 10, undefined],
      ["Chess Puzzle", 30, HELD],
      ["Golf", 10, undefined],
    ]);
    expect(groupRows(rows).find((r) => r.group === "apps")).toEqual({
      group: "apps",
      files: 2,
      bytes: 40,
      apps: 2,
    });
  });

  it("are counted for an export as in the list of kinds, one an app, whatever files it has", () => {
    const saved = file("scores", { kind: "java-data" });
    const golf = app("Golf", ["Golf.jar", "scores"], { marks: ["prebuilt"] });
    for (const [files, apps] of [
      [FILES, APPS],
      [
        [...FILES, saved],
        [...APPS.slice(0, 1), golf],
      ],
    ] as const)
      for (const prebuilt of [true, false]) {
        const kinds = groupRows(rowsOf(files, apps, prebuilt));
        for (const { written: _, ...row } of exportRows(files, apps, prebuilt)) expect(kinds).toContainEqual(row);
      }
    expect(exportRows(FILES, APPS, true).map((r) => [r.group, r.files, r.written])).toEqual([
      ["photos", 1, 1],
      ["apps", 2, 4],
    ]);
    // without what came with the phone
    expect(exportRows(FILES, APPS, false).at(1)).toEqual({ group: "apps", files: 1, bytes: 30, apps: 1, written: 3 });
    // what a person saved in an app that came with the phone goes too
    const left = exportRows([...FILES, saved], [...APPS.slice(0, 1), golf], false).at(1);
    expect(left).toEqual({ group: "apps", files: 2, bytes: 40, apps: 1, written: 4 });
  });

  it("are saved with all their files, and gone with their first", () => {
    const rows = withApps(FILES, APPS);
    expect(idsOf(rows)).toEqual(["photo.jpg", "Chess.jar", "Chess.jad", "rms", "Golf.jar"]);
    expect(withApps(FILES.slice(2), APPS).map((x) => x.name)).toEqual(["photo.jpg", "Golf"]);
    // a file of theirs that is in no app stays a file
    expect(withApps([file("odd.jar")], []).map((x) => x.name)).toEqual(["odd.jar"]);
  });

  it("stand beside the files they are installed from, which are none", () => {
    const card = file("Chess.jar on the card", { name: "Chess.jar", folder: ["Memory card"] });
    const rows = withApps([...FILES, card, file("Tool.sis", { kind: "sis" })], APPS);
    expect(rows.filter((x) => x.group === "apps").map((x) => [x.name, installerWords(x)])).toEqual([
      ["Chess.jar", "Java app installer"],
      ["Tool.sis", "Symbian app installer"],
      ["Chess Puzzle", null],
      ["Golf", null],
    ]);
    expect(groupRows(rows).find((r) => r.group === "apps")).toEqual({ group: "apps", files: 4, bytes: 60, apps: 2 });
    expect(installerWords(file("photo.jpg", { kind: "jpeg" }))).toBeNull();
  });

  it("are found by their maker too, and are files in All files", () => {
    const place = { at: "group", group: "apps" } as const;
    const found = (words: string) =>
      shownOf(listAt(withApps(FILES, APPS), place), place, words, DEFAULT_SORT).files.map((x) => x.name);
    expect([found("anna"), found("puz che"), found("golf"), found("jad")]).toEqual([
      ["Chess Puzzle"],
      ["Chess Puzzle"],
      ["Golf"],
      [],
    ]);
    expect(searchedIn(file("a.jar"))).toBe("a.jar ");
    expect(listAt(FILES, ALL_FILES).within).toHaveLength(5);
  });

  it("are the phone's own to delete where it keeps a list of them", () => {
    const [chess, golf] = APPS as [PhoneApp, PhoneApp];
    const { held: _, ...listed } = chess;
    expect(inItsMenuAlone([chess, golf], golf)).toBe(false);
    expect(inItsMenuAlone([listed, golf], golf)).toBe(true);
    // one in the Gallery's received files, and one the phone is still writing
    expect(inItsMenuAlone([golf], app("game.jar", ["game.jar"]))).toBe(false);
    expect(inItsMenuAlone([golf], { ...golf, marks: ["being-written"] })).toBe(false);
  });
});
