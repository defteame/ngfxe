// SPDX-License-Identifier: MPL-2.0
// A walk of the catalog's folder, its pictures' folder and any originals' folder: names, sizes and modification times,
// with no file opened.
// Many calls are in flight at once: over a folder shared into a container, a one-at-a-time walk of some 1,400 files
// took 3.8 s.

import { readdir, stat } from "node:fs/promises";
import { join } from "node:path";

export interface Stamp {
  size: number;
  mtimeMs: number;
}

/** A walk's result. */
export interface Scan {
  /** Whether the catalog's folder is there. */
  root: boolean;
  /** The watched files by path from the root (`dct4/6610i-rm37/facts.yaml`); null for a missing file. */
  stamps: Map<string, Stamp | null>;
  /** By path from the pictures' folder (`dct4/6610i-rm37/lead.webp`). */
  pictures: Map<string, Stamp | null>;
  /** Each product folder's own files, its pictures (`<generation>/<folder>/<name>`) and its held originals by name. */
  listings: Map<string, { files: string[]; pictures: string[]; originals: string[] }>;
  /** The files beside the generations' folders (`dct4/family-tiku.md`). */
  pages: Set<string>;
  /** The walk as one string: equal strings mean an unchanged catalog. */
  seen: string;
}

/** File-system calls in flight. */
export const PARALLEL = 48;

const ROOT_FILES = ["hardware.yaml", "corrections.yaml", "sources.yaml", "index.yaml"];

/** A product folder's watched files. */
const watched = (files: readonly string[]): string[] => files.filter((f) => f === "facts.yaml" || f === "builds.yaml");

/** Runs `work` over the items, `limit` of them at a time. */
export async function each<T>(
  items: readonly T[],
  limit: number,
  work: (item: T, index: number) => Promise<void>,
): Promise<void> {
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      await work(items[i] as T, i);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
}

async function stampOf(path: string): Promise<Stamp | null> {
  try {
    const st = await stat(path);
    return st.isFile() ? { size: st.size, mtimeMs: st.mtimeMs } : null;
  } catch {
    return null;
  }
}

/** A folder's entries of one kind, sorted; none when it is not there. */
async function entries(dir: string, kind: "dirs" | "files"): Promise<string[]> {
  try {
    return (await readdir(dir, { withFileTypes: true }))
      .filter((d) => (kind === "dirs" ? d.isDirectory() && !d.name.startsWith(".") : d.isFile()))
      .map((d) => d.name)
      .sort();
  } catch {
    return [];
  }
}

type Stamped = [file: string, stamp: Stamp | null][];

const stamped = (dir: string, files: readonly string[]): Promise<Stamped> =>
  Promise.all(files.map(async (file): Promise<Stamped[number]> => [file, await stampOf(join(dir, file))]));

/** Walks the catalog at `rootPath`, its pictures at `picturesPath` and its held originals at `originalsPath`, if any. A
 *  product folder is one with a facts.yaml or a builds.yaml. */
export async function walk(rootPath: string, picturesPath: string, originalsPath: string | null = null): Promise<Scan> {
  const root = (await stat(rootPath).catch(() => null))?.isDirectory() === true;
  const stamps = new Map(await stamped(rootPath, ROOT_FILES));
  const pictures = new Map<string, Stamp | null>();
  const listings: Scan["listings"] = new Map();
  const pages = new Set<string>();
  const folders: string[] = [];
  for (const generation of await entries(rootPath, "dirs")) {
    for (const file of await entries(join(rootPath, generation), "files")) pages.add(`${generation}/${file}`);
    for (const name of await entries(join(rootPath, generation), "dirs")) folders.push(`${generation}/${name}`);
  }
  const scanned: ({ files: string[]; shown: string[]; held: string[]; stamps: Stamped; pictures: Stamped } | null)[] =
    folders.map(() => null);
  await each(folders, PARALLEL, async (folder, i) => {
    let own: string[];
    try {
      own = (await readdir(join(rootPath, folder))).sort();
    } catch {
      return;
    }
    if (!own.includes("facts.yaml") && !own.includes("builds.yaml")) return;
    const shown = (await entries(join(picturesPath, folder), "files")).map((p) => `${folder}/${p}`);
    scanned[i] = {
      files: own,
      shown,
      held: originalsPath === null ? [] : await entries(join(originalsPath, folder), "files"),
      stamps: await stamped(join(rootPath, folder), watched(own)),
      pictures: await stamped(picturesPath, shown),
    };
  });
  folders.forEach((folder, i) => {
    const f = scanned[i];
    if (f === null || f === undefined) return;
    listings.set(folder, { files: f.files, pictures: f.shown, originals: f.held });
    for (const [file, st] of f.stamps) stamps.set(`${folder}/${file}`, st);
    for (const [file, st] of f.pictures) pictures.set(file, st);
  });
  const line = ([rel, st]: Stamped[number]) => `${rel}:${st?.size ?? "-"}:${st?.mtimeMs ?? ""}`;
  const seen = [
    `root:${String(root)}`,
    ...[...stamps].map(line),
    ...[...pictures].map((p) => `picture ${line(p)}`),
    ...[...listings].map(([folder, l]) => `${folder}/:${[...l.files, ...l.pictures].join(",")}`),
    ...[...listings].flatMap(([folder, l]) => l.originals.map((name) => `original ${folder}/${name}`)),
    ...[...pages].map((p) => `page ${p}`),
  ].join("\n");
  return { root, stamps, pictures, listings, pages, seen };
}
