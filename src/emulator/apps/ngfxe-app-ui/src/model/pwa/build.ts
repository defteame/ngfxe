// SPDX-License-Identifier: MPL-2.0
// The installable page's offline copy: which build files its service worker (`src/sw/sw.ts`) keeps, and the build's
// version. The build's plugin (`vite.config.ts`) writes them into `sw.js`; the worker routes by them (`./routes.ts`).
// - The shell, kept at install, all or nothing: the page (`./`, the folder's address: a static host answers
//   `index.html` there), its scripts, styles and fonts, icons, manifest, the access code's module (`pass/code-….js`),
//   and the core's modules (machine, LLE, sounds, PC), so the page and a phone open offline after one visit.
// - Kept on use: the factory's modules (about 10 MB that a person who never builds an image never loads), and every
//   file of a family whose modules a page loads only for it (`@ngfxe/core`'s `families.ts`: its modules and their
//   workers' scripts, each named with the family's name as a word), so a visitor who never meets it keeps none.
// - Never: the worker itself, the build's records (`.vite/`), the access link's page and script (`pass/`, always the
//   site's), *Try it*'s pages (`try/`), and the licence and notices beside the page.
//
// The version hashes every kept file's name and bytes: a deploy that changes any is a new worker and cache, the old one
// dropped; a deploy that changes none fetches nothing again.
//
// The first visit after a deploy gets the new page while the worker of the build before still runs, and that worker
// answers a file of its own list from its cache by the name alone. So a kept file's name carries a sum of its bytes: a
// name asked by the new page is then either the same file or none the old worker has. A script under a fixed name was
// answered with the old one, whose exports the new page does not know, and nothing of the page started. The build
// refuses a kept file without a sum in its name (`unsummed`) but for those of `KEPT_UNSUMMED`, and any script another
// one imports. A built-in skin's files, kept on use, are asked with their sum as the query (`../../core/skinFiles.ts`).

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
  /** Whether the bundler put a sum of the bytes into the name, where it tells (a script's); else the name is read. */
  summed?: boolean;
}

/** The access link's folder: what its page loads is served outside a gated site's code. */
export const PASS_DIR = "pass/";

/** The names the build gives its scripts (`[hash]`: the bundler's sum of the bytes). Two have none: the worker's, which
 *  the browser itself asks the server for, and the access link's own script, which no worker keeps and nothing imports. */
export function scriptName(chunk: string, entry: boolean): string {
  if (entry && chunk === "pass") return `${PASS_DIR}pass.js`;
  if (entry && chunk === "sw") return WORKER_FILE;
  if (!entry && chunk === "pass-code") return `${PASS_DIR}code-[hash].js`;
  return "assets/[name]-[hash].js";
}

/** What the worker keeps under a name without a sum (a folder ends in `/`), each with why its old copy does no harm
 *  under a later build's page. */
export const KEPT_UNSUMMED: Readonly<Record<string, string>> = {
  "index.html": "the page itself: the network's first, the kept one only offline, with the files of its own build",
  "appearance.js":
    "a script alone, importing nothing and imported by nothing: it sets the colour mode of the first frame, which the " +
    "page's own scripts then set again",
  "manifest.webmanifest": "read by the browser when the page is installed, never by the page",
  "favicon.svg": "a picture",
  "apple-touch-icon.png": "a picture",
  "icon-192.png": "a picture",
  "icon-512.png": "a picture",
  "icon-maskable-512.png": "a picture",
  "skins/": "asked with a sum of their package's bytes as the query, and kept under both (`./routes.ts`'s `keptAs`)",
  "themes/": "a development build's alone: scripts and styles named by their sums, fonts as their packages name them",
  "diag/": "a development build's alone, its script named by its sum",
};

/** A name with the bundler's sum: eight characters before the extension (`main-BHP0Apfb.js`). */
const SUMMED_NAME = /-[\w-]{8}\.[a-z0-9]+$/;

/** The kept files of a build without a sum in their names and without a reason in `KEPT_UNSUMMED`. */
export function unsummed(files: readonly BuildFile[], families: readonly string[] = []): string[] {
  return files
    .filter((f) => kindOf(f.name, families) !== null && !(f.name in KEPT_UNSUMMED))
    .filter((f) => !(f.summed ?? SUMMED_NAME.test(f.name)))
    .map((f) => f.name);
}

/** The licence and notices beside the page: never kept. */
const NOTICES: readonly string[] = ["LICENSE.txt", "NOTICE.txt", "THIRD-PARTY-NOTICES.txt"];

/** Whether the file `file` is of the family `family`: its name holds the family's name as a word or words
 *  (`…_tiku_bg.wasm`, `worker-tiku-….js`; of `upp-omap1`, `…_upp_omap1_bg.wasm`). */
function ofFamily(file: string, family: string): boolean {
  const words = (s: string) => `-${s.replace(/[_.]/g, "-")}-`;
  return words(file).includes(words(family));
}

/** Where a build file goes: kept at install, on use, or never; `families`: the families whose files are kept on use. */
export function kindOf(name: string, families: readonly string[] = []): "shell" | "later" | null {
  if (name === WORKER_FILE || name.startsWith(".vite/") || name.startsWith("try/")) return null;
  if (NOTICES.includes(name)) return null;
  if (name.startsWith(PASS_DIR)) return name.startsWith(`${PASS_DIR}code`) ? "shell" : null;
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
