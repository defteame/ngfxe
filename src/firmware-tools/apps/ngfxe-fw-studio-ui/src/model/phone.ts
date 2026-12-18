// SPDX-License-Identifier: MPL-2.0
// A phone's flash image as the Contents view shows it: the files under the folder chosen, by their folders, filtered;
// the records filtered; the words for their counts and a file's facts. The kinds' and the marks' words are
// `@ngfxe/preview`'s.

import type {
  PhoneFile,
  PhoneFiles,
  PhoneRecord,
  PhoneRecords,
  RecordState,
  SelectionView,
} from "@ngfxe/fw-studio-client";
import { kindWords, type Fact } from "@ngfxe/preview";

import { count, hex8, human, sizeText } from "./format";

/** A row of the files: a folder's heading (`key`: its own), or a file. */
export type FileItem = { key: string; folder: string; files: number } | { file: PhoneFile };

/** Whether `path` is `scope` or inside it. */
function within(path: string, scope: string): boolean {
  return path === scope || path.startsWith(`${scope}/`) || path.startsWith(`${scope}!/`);
}

/** The phone's memories, as nodes: its NOR, and its NAND where it has one and that is open; one of them alone where the
 *  other is not. */
export function memoriesOf(files: PhoneFiles): string[] {
  return [files.path, ...(files.nand === undefined ? [] : [files.nand])];
}

/** The file the selection is, or is inside (a member of a Java app's archive). */
export function fileOf(files: PhoneFiles | null, path: string): PhoneFile | null {
  return files?.files.find((f) => f.path === path || path.startsWith(`${f.path}!/`)) ?? null;
}

/** What the files are listed under: the folder or view chosen, kept while files in it are chosen; the whole image where
 *  the file chosen is outside it. */
export function scopeOf(before: string | null, s: SelectionView, files: PhoneFiles | null): string {
  const image = s.image ?? s.path;
  const file = fileOf(files, s.path);
  if (file === null) {
    // a view of the image that holds no files lists them all
    return s.path.startsWith(`${image}!/@fm`) || s.path.startsWith(`${image}!/@cnt`) ? s.path : image;
  }
  return before !== null && within(before, image) && within(file.path, before) ? before : image;
}

/** A folder as a line: `Gallery › Images`. */
export function folderWords(folder: readonly string[]): string {
  return folder.length === 0 ? "The phone's top folder" : folder.join(" › ");
}

/** What is listed besides the live files. */
export interface Shown {
  deleted: boolean;
  older: boolean;
}

/** Whether `f` is listed: a live file always, one that is no more where `shown` takes it or it is chosen. */
function isShown(f: PhoneFile, shown: Shown, chosen: string | null): boolean {
  if (f.path === chosen) return true;
  return (shown.deleted || !f.marks.includes("deleted")) && (shown.older || !f.marks.includes("older-copy"));
}

/** The files of `scope` that `shown` takes and whose name, folder or kind holds `filter`, each folder's under its heading:
 *  the live ones, then what is no more. A scope that is one of the phone's `memories` is the whole phone: its NOR's files
 *  and its NAND's. */
export function fileItems(
  files: readonly PhoneFile[],
  scope: string,
  filter: string,
  shown: Shown = { deleted: false, older: false },
  chosen: string | null = null,
  memories: readonly string[] = [],
): FileItem[] {
  const want = filter.trim().toLowerCase();
  // a deleted file's node is in the view of all of them: its place is the same folder's
  const placed = (path: string) => path.replace("!/@fm:all", "!/@fm").replace("!/@cnt:all", "!/@cnt!");
  const whole = memories.includes(scope);
  const folders = new Map<string, PhoneFile[]>();
  for (const f of files) {
    const folder = folderWords(f.folder);
    if ((!whole && !within(placed(f.path), placed(scope))) || !isShown(f, shown, chosen)) continue;
    if (![f.name, folder, kindWords(f.kind)].some((t) => t.toLowerCase().includes(want))) continue;
    folders.set(folder, [...(folders.get(folder) ?? []), f]);
  }
  return [...folders].flatMap(([folder, held]): FileItem[] => [
    { key: `folder ${folder}`, folder, files: held.length },
    ...held.map((file) => ({ file })),
  ]);
}

/** A record's state, as its row and its filter say it. */
export const STATES: Record<RecordState, string> = {
  live: "Live",
  "older-copy": "Older copies",
  deleted: "Deleted",
  unfinished: "Not finished",
};

/** The records in `states` whose reference (`158/73`) starts with `filter`, whose address holds it, or whose use does. */
export function recordItems(
  table: PhoneRecords,
  filter: string,
  states: ReadonlySet<RecordState> = new Set<RecordState>(["live"]),
): PhoneRecord[] {
  const want = filter.trim().toLowerCase();
  const uses = new Set(table.uses.filter((u) => u.words.toLowerCase().includes(want)).map((u) => u.record));
  return table.records.filter(
    (r) =>
      states.has(r.state) &&
      (want === "" ||
        r.name.startsWith(want) ||
        hex8(r.address).toLowerCase().includes(want) ||
        (/[a-z]/.test(want) && !want.startsWith("0x") && uses.has(r.record))),
  );
}

/** A record's node: a live one's by its reference, any other's by its address. */
export function recordNode(table: PhoneRecords, r: PhoneRecord): string {
  return r.state === "live" ? `${table.view}/${r.name}` : `${table.history}/${hex8(r.address)}`;
}

/** What an image holds: "34 folders, 73 files (762.0 KiB)". */
export function holdsWords(f: PhoneFiles): string {
  const sum = (of: (s: PhoneFiles["stores"][number]) => number) => f.stores.reduce((n, s) => n + of(s), 0);
  const folders = count(
    sum((s) => s.folders),
    "folder",
  );
  const files = count(
    sum((s) => s.files),
    "file",
  );
  return `${folders}, ${files} (${human(sum((s) => s.bytes))})`;
}

/** What *Save all…* takes: how many files, and their bytes. A file whose bytes are gone has nothing to save, and what the
 *  phone no longer has is never in it. */
export function savedBy(files: readonly PhoneFile[], prebuilt: boolean): { files: number; bytes: number } {
  const not: PhoneFile["marks"] = ["no-data", "deleted", "older-copy", ...(prebuilt ? [] : (["prebuilt"] as const))];
  const taken = files.filter((f) => !f.marks.some((m) => not.includes(m)));
  return { files: taken.length, bytes: taken.reduce((n, f) => n + f.size, 0) };
}

/** A file's own facts, after its preview's: where it is, and what the phone's store says of it. */
export function phoneFacts(f: PhoneFile): Fact[] {
  const locked = f.marks.includes("forward-locked") ? " (forward-locked on the phone)" : "";
  const other = f.recorded_size !== undefined && f.recorded_size !== f.size;
  return [
    { name: "Folder", value: folderWords(f.folder) },
    { name: "Attributes", value: `${f.attributes}${locked}` },
    { name: "Object", value: f.id },
    ...(f.record === undefined ? [] : [{ name: "Data record", value: f.record }]),
    ...(other ? [{ name: "Recorded size", value: sizeText(f.recorded_size ?? 0) }] : []),
  ];
}
