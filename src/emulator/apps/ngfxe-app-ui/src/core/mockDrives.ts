// SPDX-License-Identifier: MPL-2.0
// The drives of the demo's Series 60 phone, as the core lists them: a person's files where such a phone keeps them, and
// around them a made-up system, with a hidden file, an empty folder and a folder of hundreds of files.

import type { DriveFile, DriveList, DriveName, DriveView, PhoneFile } from "./types";

type Folder = readonly [path: string, files: readonly (readonly [name: string, size: number])[]];

const SYSTEM: Readonly<Record<DriveName, readonly Folder[]>> = {
  phone: [
    ["Nokia", []],
    ["System", []],
    ["System/Apps/Clock", [["Clock.ini", 214]]],
    [
      "System/Data",
      [
        ["Applications.dat", 12_480],
        ["Calendar", 4096],
        ["Contacts.cdb", 45_056],
        ["Logs.dat", 8192],
        ["Profiles.ini", 1310],
      ],
    ],
    ["System/Mail", [["Index", 6144]]],
    ["System/Mail/00001001_S", [["00100000", 320]]],
    ["System/Temp", []],
  ],
  card: [
    ["System", []],
    ["System/Apps", []],
    ["System/Data", [["Backup.dat", 512]]],
  ],
  built_in: [
    ["Nokia/Sounds", [["Morning.mid", 9216]]],
    [
      "System/Apps/Calendar",
      [
        ["Calendar.aif", 5120],
        ["Calendar.app", 88_064],
        ["Calendar.rsc", 11_264],
      ],
    ],
    [
      "System/Apps/Camera",
      [
        ["Camera.aif", 4608],
        ["Camera.app", 120_832],
      ],
    ],
    ["System/Fonts", [["Letters.gdr", 402_432]]],
    [
      "System/Libs",
      Array.from({ length: 460 }, (_, i) => [`Library${String(i + 1).padStart(3, "0")}.dll`, 4096 + i * 172] as const),
    ],
  ],
};

/** Each drive's folder in an export. */
const LETTERS: Readonly<Record<DriveName, string>> = { phone: "C", card: "E", built_in: "Z" };

/** A name's kind, for the few the demo has. */
const KINDS: readonly (readonly [RegExp, DriveFile["kind"]])[] = [
  [/\.mid$/i, "midi"],
  [/\.ini$/i, "text"],
];

/** Where the demo's person keeps a file on such a phone. */
const PLACES: Readonly<Record<string, string>> = {
  Images: "Nokia/Images",
  Graphics: "Nokia/Images",
  Tones: "Nokia/Sounds/Digital",
  Recordings: "Nokia/Sounds/Digital",
  "Video clips": "Nokia/Videos",
  Themes: "System/Themes",
};

/** Where such a phone keeps a person's file of the demo's `folder`, its path on C:; null where the system keeps it. */
export function personsPlace(folder: readonly string[]): string[] | null {
  const path = PLACES[folder.at(-1) ?? ""];
  return path?.startsWith("Nokia/") === true ? path.split("/") : null;
}

/** The folders of a person's on such a phone's C: at the start, and whether the phone counts on each. */
export const PERSONS: readonly (readonly [path: string, stays: boolean])[] = [
  ["Nokia", true],
  ["Nokia/Images", true],
  ["Nokia/Sounds", true],
  ["Nokia/Sounds/Digital", false],
  ["Nokia/Videos", true],
];

/** A number for a text, another for almost any other. */
const mark = (text: string) => {
  let n = 7;
  for (let i = 0; i < text.length; i++) n = (Math.imul(n, 31) + text.charCodeAt(i)) >>> 0;
  return n;
};

/** What `files` (a person's) and the made-up system are on the drives, with the folders made on the card (`folders`) and in
 *  the phone's memory (`own`); without a card no E:, and no C: where the phone's memory can't be read. */
export function demoDrives(
  files: readonly PhoneFile[],
  has: { card: boolean; phone: boolean; folders?: readonly string[]; own?: readonly string[] },
) {
  const names: DriveName[] = [
    ...(has.phone ? ["phone" as const] : []),
    ...(has.card ? ["card" as const] : []),
    "built_in",
  ];
  const lists = new Map<string, DriveList>();
  const views = names.map((drive): DriveView => {
    const at = new Map<string, DriveFile[]>([["", []]]);
    const into = (path: string) => {
      const parts = path === "" ? [] : path.split("/");
      for (let i = 1; i <= parts.length; i++) {
        const over = parts.slice(0, i).join("/");
        if (!at.has(over)) at.set(over, []);
      }
      return at.get(path) ?? [];
    };
    for (const [path, own] of SYSTEM[drive])
      into(path).push(
        ...own.map(([name, size]): DriveFile => {
          const kind = KINDS.find(([ends]) => ends.test(name))?.[1] ?? "unknown";
          return { id: `@${drive}/${path}/${name}`, name, size, kind, crc: mark(name) & 0xffff };
        }),
      );
    for (const f of files) {
      const card = f.held?.card === true;
      if (drive === "built_in" || card !== (drive === "card")) continue;
      const folder = f.folder.at(-1) ?? "";
      const path = card
        ? (f.held?.folder ?? []).join("/")
        : (f.held?.folder.join("/") ?? PLACES[folder] ?? `System/Apps/${folder}`);
      const { id, name = "", size, kind, crc, time } = f;
      into(path).push({ id: `@${id}`, name, size, kind, crc, ...(time === undefined ? {} : { time }) });
    }
    if (drive === "card") for (const path of has.folders ?? []) into(path);
    if (drive === "phone") for (const path of has.own ?? []) into(path);
    const folders = [...at]
      .sort(([a], [b]) => (a.toLowerCase() < b.toLowerCase() ? -1 : 1))
      .map(([path, own]) => ({ path: path === "" ? [] : path.split("/"), files: own }));
    const list: DriveList = { drive, folders };
    const all = folders.flatMap((f) => f.files);
    const id = `drive-${drive}-${mark(JSON.stringify(list)).toString(16)}`;
    lists.set(id, list);
    return { drive, letter: LETTERS[drive], files: all.length, bytes: all.reduce((n, f) => n + f.size, 0), list: id };
  });
  return {
    views,
    list: (id: string) => lists.get(id),
    /** The files of the lists, each in its drive's folder: a person's of `files` as they are known there. */
    all: (): PhoneFile[] =>
      [...lists.values()].flatMap(({ drive, folders }) =>
        folders.flatMap(({ path, files: own }) =>
          own.map((f): PhoneFile => {
            const { marks, group } = files.find((x) => `@${x.id}` === f.id) ?? {
              marks: drive === "built_in" ? (["prebuilt"] as const) : [],
              group: "other",
            };
            const folder = ["File system", LETTERS[drive], ...path];
            return { ...f, kind_by: "extension", marks: [...marks], group, folder };
          }),
        ),
      ),
    /** The file `id` of a list that is not a person's, as a save takes it. */
    file(id: string): PhoneFile | undefined {
      for (const { folders } of lists.values())
        for (const { path, files: own } of folders) {
          const f = own.find((x) => x.id === id);
          if (f) return { ...f, kind_by: "extension", marks: [], group: "other", folder: path };
        }
      return undefined;
    },
  };
}
