// SPDX-License-Identifier: MPL-2.0
// The installable page's offline copy: which build files its service worker (`src/sw/sw.ts`) keeps, and the build's
// version. The build's plugin (`vite.config.ts`) writes them into `sw.js`; the worker routes by them (`./routes.ts`).
// - The shell, kept at install, all or nothing: the page (`./`, the folder's address: a static host answers
//   `index.html` there), its scripts, styles and fonts, icons, manifest, the access code's module (`pass/code.js`), and
//   the core's modules (machine, LLE, sounds, PC), so the page and a phone open offline after one visit.
// - Kept on use: the factory's modules (about 10 MB that a person who never builds an image never loads), and every
//   file of a family whose modules a page loads only for it (`@ngfxe/core`'s `families.ts`: its modules and their
//   workers' scripts, each named with the family's name as a word), so a visitor who never meets it keeps none.
// - Never: the worker itself, the build's records (`.vite/`), the access link's page and script (`pass/`, always the
//   site's), *Try it*'s pages (`try/`), and the licence and notices beside the page.
//
// The version hashes every kept file's name and bytes: a deploy that changes any is a new worker and cache, the old one
// dropped; a deploy that changes none fetches nothing again.

/** What the worker is built with: the version and the files it keeps (paths from the page's folder). */
export interface Build {
  version: string;
  /** Kept at install, all or nothing. */
  shell: string[];
  /** Kept the first time a page asks. */
  later: string[];
}

/** The text in the worker's source the build replaces with its description. */
export const BUILD_PLACEHOLDER = "__NGFXE_SW_BUILD__";

export const WORKER_FILE = "sw.js";

/** The page's own address in the lists: its folder's. */
export const PAGE = "./";

export interface BuildFile {
  name: string;
  bytes: Uint8Array | string;
}

/** The licence and notices beside the page: never kept. */
const NOTICES: readonly string[] = ["LICENSE.txt", "NOTICE.txt", "THIRD-PARTY-NOTICES.txt"];

/** Whether the file `file` is of the family `family`: its name holds the family's name as a word (`…_tiku_bg.wasm`,
 *  `worker-tiku-….js`). */
function ofFamily(file: string, family: string): boolean {
  return file.split(/[-_.]/).includes(family);
}

/** Where a build file goes: kept at install, on use, or never; `families`: the families whose files are kept on use. */
export function kindOf(name: string, families: readonly string[] = []): "shell" | "later" | null {
  if (name === WORKER_FILE || name.startsWith(".vite/") || name.startsWith("try/")) return null;
  if (NOTICES.includes(name)) return null;
  if (name.startsWith("pass/")) return name === "pass/code.js" ? "shell" : null;
  const file = name.slice(name.lastIndexOf("/") + 1);
  if (file.endsWith(".wasm") && file.startsWith("ngfxe_web_factory")) return "later";
  if (families.some((f) => ofFamily(file, f))) return "later";
  return "shell";
}

/** The build's description, its files' bytes hashed by `hash` (a hex digest of the parts, in order); a file of one
 *  of `families` is kept on use. */
export function describeBuild(
  files: readonly BuildFile[],
  hash: (parts: (string | Uint8Array)[]) => string,
  families: readonly string[] = [],
): Build {
  const kept = files
    .map((f) => ({ ...f, name: f.name === "index.html" ? PAGE : f.name, kind: kindOf(f.name, families) }))
    .filter((f) => f.kind !== null)
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  const parts: (string | Uint8Array)[] = [];
  for (const f of kept) parts.push(`${f.kind ?? ""} ${f.name}\n`, f.bytes, "\n");
  return {
    version: hash(parts).slice(0, 16),
    shell: kept.filter((f) => f.kind === "shell").map((f) => f.name),
    later: kept.filter((f) => f.kind === "later").map((f) => f.name),
  };
}

/** A build's description as the worker reads it back, or an error. */
export function readBuild(text: string): Build {
  const v: unknown = JSON.parse(text);
  const list = (x: unknown): x is string[] => Array.isArray(x) && x.every((s) => typeof s === "string");
  if (typeof v !== "object" || v === null) throw new Error("the worker's build: not an object");
  const b = v as Record<string, unknown>;
  if (typeof b.version !== "string" || !/^[0-9a-f]{16}$/.test(b.version) || !list(b.shell) || !list(b.later))
    throw new Error("the worker's build: a version and two lists of files");
  return { version: b.version, shell: b.shell, later: b.later };
}
