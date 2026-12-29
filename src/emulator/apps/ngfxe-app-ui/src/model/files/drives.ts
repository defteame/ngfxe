// SPDX-License-Identifier: MPL-2.0
// The drives of a Symbian phone in *All files*: every file of its own memory, its memory card and its ROM, the system's too, by
// their real names. The listing has a line a drive and the page asks for a drive's list where it shows it. A file that is in the
// listing too (a person's) is shown as it is known there: its kind, its marks, and whether it can be deleted.

import type { DriveList, DriveName, DriveView, FilesView, FolderHeld, PhoneFile, PhoneFolder } from "../../core/types";
import type { FolderRow, Place } from "./listing";

const NAMES: Readonly<Record<DriveName, string>> = {
  phone: "Phone memory",
  card: "Memory card",
  built_in: "Built-in files",
};

/** A drive's name at the top of *All files*, with the letter the phone's own programs know it by: `Memory card (E:)`. */
export const driveName = ({ drive, letter }: Pick<DriveView, "drive" | "letter">): string =>
  `${NAMES[drive]} (${letter}:)`;

/** The drive of such a name; null for another name. */
export function driveOf(name: string | undefined): DriveName | null {
  const at = /^(.+) \([A-Z]:\)$/.exec(name ?? "")?.[1];
  return (Object.keys(NAMES) as DriveName[]).find((d) => NAMES[d] === at) ?? null;
}

/** The lists read, each with its id. */
export type DriveLists = Readonly<Partial<Record<DriveName, { id: string; list: DriveList }>>>;

/** A folder of *All files*; `held`: files can be put into it; `stays`: the phone counts on it, so it is not deleted. */
export interface FolderAt {
  folder: readonly string[];
  held?: FolderHeld;
  stays?: boolean;
}

/** The drive a place is on; null elsewhere, and where every drive is. */
export const driveAt = (place: Place): DriveName | null => driveOf(place.at === "folder" ? place.path[0] : undefined);

/** The names over the folder shown, from its drive's; empty at the drive itself, and off the drives. */
export function overAt(place: Place): string {
  return place.at === "folder" && driveAt(place) !== null ? place.path.slice(0, -1).join(" › ") : "";
}

/** The letter in a drive's name: `C:`. */
export const letterIn = (name: string): string | undefined => /\(([A-Z]:)\)$/.exec(name)?.[1];

/** A way of folders with a drive's letter alone in place of its name, as a row says where its file is. */
export function byLetter(path: readonly string[]): string {
  const [top, ...rest] = path;
  const letter = driveOf(top) === null ? undefined : letterIn(top ?? "");
  return (letter === undefined ? path : [letter, ...rest]).join(" › ");
}

/** The drives' rows as the listing itself has them, there before their lists are. */
export const driveRows = (view: FilesView, prebuilt: boolean): FolderRow[] =>
  (view.drives ?? [])
    .filter((d) => prebuilt || d.drive !== "built_in")
    .map((d) => ({ name: driveName(d), path: [driveName(d)], files: d.files, bytes: d.bytes }));

/** Whether every drive of `view` has a list; one read before stands until the next is there. */
export const drivesRead = (view: FilesView, lists: DriveLists): boolean =>
  (view.drives ?? []).every((d) => lists[d.drive] !== undefined);

/** What the id of a file in a drive's list begins with; the rest is its id in the listing. */
const ON_DRIVE = "@";

/** A file's id in the listing, from the one it has in its drive's list. */
export const listedId = (id: string): string => (id.startsWith(ON_DRIVE) ? id.slice(ON_DRIVE.length) : id);

/** Whether a file is known by its folder's entry alone: a phone's own, whose bytes nothing here looks into. */
export const bare = (f: Pick<PhoneFile, "id" | "kind_by">): boolean =>
  f.id.startsWith(ON_DRIVE) && f.kind_by === "extension";

/** The files of the drives as rows of *All files*, drive by drive. */
export function filesOnDrives(view: FilesView, lists: DriveLists): PhoneFile[] {
  const known = new Map(view.files.map((f) => [ON_DRIVE + f.id, f]));
  return (view.drives ?? []).flatMap(({ drive, letter }) =>
    (lists[drive]?.list.folders ?? []).flatMap(({ path, files }) => {
      const folder = [driveName({ drive, letter }), ...path];
      return files.map((f): PhoneFile => {
        const own = known.get(f.id);
        if (own !== undefined) return { ...own, id: f.id, name: f.name, folder };
        const marks = drive === "built_in" ? (["prebuilt"] as const) : [];
        return { ...f, kind_by: "extension", marks: [...marks], group: "other", folder };
      });
    }),
  );
}

/** A folder's place among those of its drive, for a look-up. */
const key = (drive: DriveName, path: readonly string[]) => [drive, ...path].join("/");

/** The folders of the drives, those with nothing in them too, a drive's top before what is in it. A folder that takes files,
 *  of the memory card or a person's own in the phone's memory, is the listing's. */
export function foldersOnDrives(view: FilesView, lists: DriveLists): FolderAt[] {
  const takes = new Map((view.folders ?? []).map((f) => [key(f.held.card ? "card" : "phone", f.held.path), f]));
  return (view.drives ?? []).flatMap(({ drive, letter }) =>
    (lists[drive]?.list.folders ?? []).map(({ path }) => {
      const folder = [driveName({ drive, letter }), ...path];
      const own = takes.get(key(drive, path));
      return own === undefined ? { folder } : { folder, held: own.held, ...(own.stays ? { stays: true } : {}) };
    }),
  );
}

/** `f` as a folder files are put into; null where it takes none. */
export const takesFiles = (f: FolderAt | null): PhoneFolder | null =>
  f?.held === undefined ? null : { folder: [...f.folder], held: f.held, ...(f.stays ? { stays: true } : {}) };

/** A folder with all there is in it, each as a delete over a link names it: on a drive what the listing leaves out (the small
 *  pictures the phone makes of the others) by its folder's entry; on a phone without drives what the phone itself finds
 *  there beside them keeps the folder. */
export function allIn(
  view: FilesView,
  lists: DriveLists,
  { folder, held: { card, path: top } }: PhoneFolder,
): { files: PhoneFile[]; folders: PhoneFolder[] } {
  if (view.drives === undefined) {
    const within = (on: boolean | undefined, at: readonly string[]) =>
      (on === true) === (card === true) && top.every((name, i) => at[i] === name);
    return {
      files: view.files.filter((f) => f.held !== undefined && within(f.held.card, f.held.folder)),
      folders: (view.folders ?? []).filter((f) => within(f.held.card, f.held.path)),
    };
  }
  const inside = (at: readonly string[]) => folder.every((name, i) => at[i] === name);
  const on = card === true ? { card } : {};
  return {
    files: filesOnDrives(view, lists)
      .filter((f) => inside(f.folder))
      .map((f) => ({
        ...f,
        held: f.held ?? { folder: f.folder.slice(1), name: f.name ?? "", size: f.size, ...on },
      })),
    folders: foldersOnDrives(view, lists)
      .filter((f) => inside(f.folder))
      .map((f) => {
        const path = f.folder.slice(1);
        return { folder: [...f.folder], held: f.held ?? { path, words: f.folder.join(" › "), ...on } };
      }),
  };
}
