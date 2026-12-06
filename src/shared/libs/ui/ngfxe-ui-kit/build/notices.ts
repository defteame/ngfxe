// SPDX-License-Identifier: MPL-2.0
/// <reference types="node" />
// The notices a page's build writes beside its index.html (a Vite plugin in the web app's, the firmware studio's and
// the landing's configs), since Vite keeps no licence comment in its output: `THIRD-PARTY-NOTICES.txt`, with each text
// once, and ngfxe's own `LICENSE.txt` and `NOTICE.txt`. The third-party notices list:
//
// - the npm packages the page is built from: the production dependencies of its workspace packages, followed through
//   `package-lock.json` as npm installed them (the workspace's own packages followed, not listed), so every package
//   that can reach the page is listed, each with its licence files' texts. A package with no licence file needs a row
//   in `repo-policy.toml [notices] npm` (its licence, the copyright line its repository's licence reads, where it was
//   read), whose standard text is in `data/licences/`; without one the build fails, naming it;
// - what the build writes into the page's scripts though no dependency names it (`BUILD_WRITES`: Vite's module-preload
//   helper, Rolldown's runtime helpers);
// - other projects' code in the followed workspace packages: each `.ts`, `.tsx` or `.css` file under a package's `src/`
//   whose SPDX expression is more than MPL-2.0 (`MPL-2.0 AND MIT`: the kit's shadcn/ui components), with its notice,
//   the first fenced `text` block that names a copyright, as `cargo xtask notices` reads a crate's (`otherCode`); a
//   file without one fails the build, naming it.
//
// `cargo xtask web build` adds the crates of the WebAssembly modules a page loads (`cargo xtask notices`) to the web
// app's and the studio's notices.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import type { Plugin } from "vite";

/** The repository's root: six folders above this file's (src/shared/libs/ui/ngfxe-ui-kit/build/). */
const ROOT = fileURLToPath(new URL("../../../../../../", import.meta.url));

/** The notices' file, beside the page. */
export const NOTICES_FILE = "THIRD-PARTY-NOTICES.txt";

/** A lock's package entry, as far as the notices read it. */
interface LockEntry {
  version?: string;
  license?: string;
  link?: boolean;
  resolved?: string;
  dependencies?: Record<string, string>;
  optionalDependencies?: Record<string, string>;
  peerDependencies?: Record<string, string>;
}

/** A row of `[notices] npm`: a package with no licence file in it. */
export interface NoticeRow {
  package: string;
  licence: string;
  copyright?: string;
  read?: string;
}

/** A package the page is built from: its lock path, name, version and licence. */
export interface Shipped {
  path: string;
  name: string;
  version: string;
  licence: string;
}

/** The lock path a package `dep` needed from the lock path `from` resolves to, as npm lays packages out: its own
 *  `node_modules/`, then each enclosing package's, then the root's. `null`: not installed. */
function lookup(packages: Record<string, LockEntry>, from: string, dep: string): string | null {
  let base = from;
  for (;;) {
    const key = base === "" ? `node_modules/${dep}` : `${base}/node_modules/${dep}`;
    if (key in packages) return key;
    if (base === "") return null;
    const at = base.lastIndexOf("node_modules/");
    // a nested package's parent is the package whose node_modules holds it; a workspace's is the root
    base = at <= 0 ? "" : base.slice(0, at - 1);
  }
}

/** The packages that can reach a page built from the workspace packages `workspaces` (their lock paths): their
 *  production dependencies in the lock's `packages`, followed. Sorted by name, then version. */
export function shippedPackages(packages: Record<string, LockEntry>, workspaces: readonly string[]): Shipped[] {
  return walk(packages, workspaces).shipped;
}

/** The walk `shippedPackages` takes: the packages it lists, and the workspace's own packages it followed (their
 *  folders: `workspaces` and every package a link of theirs resolves to), sorted. */
export function walk(
  packages: Record<string, LockEntry>,
  workspaces: readonly string[],
): { shipped: Shipped[]; own: string[] } {
  const seen = new Set<string>();
  const out = new Map<string, Shipped>();
  const own = new Set<string>();
  const visit = (path: string, ours: boolean): void => {
    if (seen.has(path)) return;
    seen.add(path);
    const e = packages[path];
    if (e === undefined) throw new Error(`the lock has no package at ${path}`);
    if (e.link === true) {
      if (e.resolved === undefined) throw new Error(`the lock's link ${path} resolves nowhere`);
      visit(e.resolved, true);
      return;
    }
    if (ours) {
      own.add(path);
    } else {
      const name = path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
      out.set(path, { path, name, version: e.version ?? "", licence: e.license ?? "(none)" });
    }
    const needs = { ...e.peerDependencies, ...e.optionalDependencies, ...e.dependencies };
    for (const dep of Object.keys(needs)) {
      const at = lookup(packages, path, dep);
      // a peer or an optional dependency npm did not install is not part of the page
      if (at === null) {
        if (e.dependencies?.[dep] !== undefined) throw new Error(`${path} needs ${dep}, which the lock does not hold`);
        continue;
      }
      visit(at, false);
    }
  };
  for (const w of workspaces) visit(w, true);
  const shipped = [...out.values()].sort((a, b) =>
    a.name === b.name ? (a.version < b.version ? -1 : 1) : a.name < b.name ? -1 : 1,
  );
  return { shipped, own: [...own].sort() };
}

/** A row of `BUILD_WRITES`: the package, what of its code the build writes, a licence file its licence names. */
export interface BuildWrites {
  name: string;
  what: string;
  also?: string;
}

/** What the build writes into a page's scripts though no dependency names it: the npm package whose code it is, what
 *  the code is, and any extra licence file the package's licence names, read beside its `LICENSE*`. Vite's
 *  module-preload helper; Rolldown's runtime helpers, written where a page's modules need them (CommonJS interop, a
 *  module's namespace), its licence naming `THIRD-PARTY-LICENSE` for the parts derived from Rollup and esbuild.
 *  `notices.rs`'s `BUILD_WRITES` lists the same for the desktop programs. */
export const BUILD_WRITES: readonly BuildWrites[] = [
  { name: "vite", what: "its module-preload helper" },
  { name: "rolldown", what: "its runtime helpers (CommonJS interop, module namespaces)", also: "THIRD-PARTY-LICENSE" },
];

/** A source file's SPDX expression, from its first line, when it is more than MPL-2.0 (`notices.rs`'s
 *  `other_licence`). */
export function otherLicence(text: string): string | null {
  const first = text.split("\n", 1)[0] ?? "";
  const at = first.indexOf("SPDX-License-Identifier:");
  if (at < 0) return null;
  const expr = first
    .slice(at + "SPDX-License-Identifier:".length)
    .trim()
    .replace(/\*\/$/, "")
    .trim();
  return expr === "MPL-2.0" ? null : expr;
}

/** Each line of a source file as its comment's words, the markers taken off (`//`, `///`, `//!`; a block comment's
 *  `/*`, a line's leading `*`, its `*\/`), or null for a line that is no comment. */
function commentWords(text: string): (string | null)[] {
  const out: (string | null)[] = [];
  let open = false;
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    let l = line.trimStart();
    if (!open && l.startsWith("//")) {
      out.push(
        l
          .replace(/^\/\/[/!]?/, "")
          .replace(/^ /, "")
          .trimEnd(),
      );
      continue;
    }
    if (!open && l.startsWith("/*")) {
      open = true;
      l = l.slice(2);
    }
    if (!open) {
      out.push(null);
      continue;
    }
    l = l.replace(/^\*(?!\/)/, "");
    const end = l.indexOf("*/");
    if (end >= 0) {
      open = false;
      l = l.slice(0, end);
    }
    out.push(l.replace(/^ /, "").trimEnd());
  }
  return out;
}

/** The notice a source file keeps: its first fenced `text` block that names a copyright, its comments' markers taken
 *  off (`notices.rs`'s `notice_block`); null where it keeps none. */
export function noticeBlock(text: string): string | null {
  let block: string[] | null = null;
  for (const words of commentWords(text)) {
    if (words === null) {
      if (block !== null) return null;
      continue;
    }
    if (block === null) {
      if (words.trim() === "```text") block = [];
    } else if (words.trim() === "```") {
      if (block.some((l) => /copyright/i.test(l))) return block.join("\n");
      block = null;
    } else {
      block.push(words);
    }
  }
  return null;
}

/** A file of another project's code in one of the workspace's own packages: its path from the root, its SPDX
 *  expression and its notice (null: it keeps none). */
export interface OtherCode {
  path: string;
  licence: string;
  notice: string | null;
}

/** The files of other projects' code in the workspace packages `own` (their folders, from `root`): each `.ts`, `.tsx`
 *  or `.css` file under a package's `src/` whose SPDX expression is more than MPL-2.0, sorted. */
export function otherCode(root: string, own: readonly string[]): OtherCode[] {
  const out: OtherCode[] = [];
  const visit = (dir: string): void => {
    if (!existsSync(dir)) return;
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, e.name);
      if (e.isDirectory()) {
        if (e.name !== "node_modules") visit(p);
      } else if (/\.(tsx?|css)$/.test(e.name)) {
        const text = readFileSync(p, "utf8");
        const licence = otherLicence(text);
        if (licence !== null)
          out.push({ path: relative(root, p).replace(/\\/g, "/"), licence, notice: noticeBlock(text) });
      }
    }
  };
  for (const pkg of own) visit(join(root, pkg, "src"));
  return out.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}

/** `repo-policy.toml [notices] npm`'s rows (one inline table a row, its strings in double quotes). */
export function noticeRows(policy: string): NoticeRow[] {
  const section =
    policy
      .replace(/\r\n/g, "\n")
      .split(/^\[notices\]$/m)[1]
      ?.split(/^\[/m)[0] ?? "";
  const block = /^npm\s*=\s*\[([\s\S]*?)^\]/m.exec(section)?.[1] ?? "";
  const rows: NoticeRow[] = [];
  for (const [table] of block.matchAll(/\{[^}]*\}/g)) {
    const field = (k: string): string | undefined => new RegExp(`\\b${k}\\s*=\\s*"([^"]*)"`).exec(table)?.[1];
    const pkg = field("package");
    const licence = field("licence");
    if (pkg === undefined || licence === undefined) throw new Error(`[notices] npm: a row without package or licence`);
    const row: NoticeRow = { package: pkg, licence };
    const copyright = field("copyright");
    const read = field("read");
    if (copyright !== undefined) row.copyright = copyright;
    if (read !== undefined) row.read = read;
    rows.push(row);
  }
  return rows;
}

/** The licence texts, each once, numbered under `N`. */
class Texts {
  readonly texts: string[] = [];
  readonly #index = new Map<string, number>();

  number(body: string): string {
    const text = body.replace(/\r\n/g, "\n").trimEnd();
    let n = this.#index.get(text);
    if (n === undefined) {
      this.texts.push(text);
      n = this.texts.length;
      this.#index.set(text, n);
    }
    return `[N${n}]`;
  }
}

/** A row's text: its licence's standard text (`data/licences/`), after its copyright line. */
function rowText(row: NoticeRow, root: string): string {
  const file = { MIT: "mit-body.txt", "Apache-2.0": "apache-2.0.txt" }[row.licence];
  if (file === undefined) throw new Error(`[notices] npm: ${row.package}: no standard text for ${row.licence}`);
  const body = readFileSync(join(root, "data/licences", file), "utf8");
  return row.copyright === undefined ? body : `${row.copyright}\n\n${body}`;
}

/** A package folder's licence files (`LICENSE*`, `LICENCE*`, `COPYING*`, `NOTICE*`, `UNLICENSE*`, and `also`, a file
 *  its licence names, where the folder holds it), sorted. */
function licenceFiles(dir: string, also?: string): string[] {
  return readdirSync(dir)
    .filter((n) => (/^(licen[cs]e|copying|notice|unlicense)/i.test(n) || n === also) && statSync(join(dir, n)).isFile())
    .sort();
}

/** The notices of the page `title` built from `workspaces` (lock paths), the repository at `root`. */
export function renderNotices(title: string, workspaces: readonly string[], root: string = ROOT): string {
  const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")) as {
    packages: Record<string, LockEntry>;
  };
  const rows = noticeRows(readFileSync(join(root, "repo-policy.toml"), "utf8"));
  const { shipped, own } = walk(lock.packages, workspaces);
  const written = BUILD_WRITES.map(({ name, what, also }): Shipped & { what: string; also: string | undefined } => {
    const path = `node_modules/${name}`;
    const e = lock.packages[path];
    if (e === undefined) throw new Error(`the lock has no ${name}, whose code the build writes into the page`);
    return { path, name, version: e.version ?? "", licence: e.license ?? "(none)", what, also };
  });
  const code = otherCode(root, own);
  const bare = code.filter((c) => c.notice === null);
  if (bare.length > 0)
    throw new Error(
      `${bare.map((c) => `${c.path} (${c.licence})`).join(", ")}: keeps no notice — a fenced \`text\` block naming ` +
        "the copyright, as the other project's licence asks",
    );
  const texts = new Texts();
  /** A package's lines: its name, version, licence and repository (and `why`), then its licence files' texts (`also`
   *  among them, a file its licence names). */
  const listed = (p: Shipped, why = "", also?: string): string[] => {
    const dir = join(root, p.path);
    const meta = JSON.parse(readFileSync(join(dir, "package.json"), "utf8")) as {
      repository?: string | { url?: string };
      homepage?: string;
    };
    const repo = typeof meta.repository === "string" ? meta.repository : (meta.repository?.url ?? meta.homepage);
    const line = `- ${p.name} ${p.version} -- ${p.licence}${repo === undefined ? "" : ` <${repo}>`}${why}`;
    const files = licenceFiles(dir, also);
    if (files.length > 0)
      return [line, `  ${files.map((f) => `${f} ${texts.number(readFileSync(join(dir, f), "utf8"))}`).join(", ")}`];
    const row = rows.find((r) => r.package === p.name);
    if (row === undefined)
      throw new Error(
        `${p.name}@${p.version}: no licence file in its package and no row in repo-policy.toml [notices] npm`,
      );
    const read = row.read === undefined ? "" : `, its holders as read at ${row.read}`;
    return [line, `  no licence file in its package: ${row.licence} ${texts.number(rowText(row, root))}${read}`];
  };
  const lines = shipped.flatMap((p) => listed(p));
  const built = written.flatMap((p) => listed(p, `: ${p.what}, in the page's scripts`, p.also));
  const coded = code.map((c) => `- ${c.path} (${c.licence}): its notice ${texts.number(c.notice ?? "")}`);
  /** A section: a blank line, its heading underlined, a blank line, its lines (or a word that it has none). */
  const section = (words: string, items: readonly string[]): string[] => [
    "",
    words,
    "-".repeat(words.length),
    "",
    ...(items.length > 0 ? items : ["(none)"]),
  ];
  const head = `${title}: third-party notices`;
  const out = [
    head,
    "=".repeat(head.length),
    "",
    "ngfxe itself is MPL-2.0 (LICENSE.txt; NOTICE.txt). This page is built with the npm packages below, each under its",
    "own licence, and carries what its build writes into its scripts and the code of other projects in ngfxe's own",
    "packages; each names its licence files or its notice, whose texts follow, numbered, each text once. Where the",
    "page loads ngfxe's WebAssembly modules, the Rust crates they are built from follow these texts.",
    ...section(`npm packages (${shipped.length})`, lines),
    ...section(`Written into the page by its build (${written.length})`, built),
    ...section(`Code of other projects in ngfxe's own packages (${code.length})`, coded),
    "",
    "The licence texts and notices",
    "-----------------------------",
  ];
  texts.texts.forEach((t, i) => out.push("", `[N${i + 1}]`, t));
  return `${out.join("\n")}\n`;
}

/** The plugin: `title` names the page in the notices' head; `workspaces` are the lock paths of the workspace packages
 *  the page is built from (its own, and any whose code it bundles beside its dependencies). */
export function notices(title: string, workspaces: readonly string[]): Plugin {
  return {
    name: "ngfxe-notices",
    apply: "build",
    generateBundle() {
      for (const f of ["LICENSE", "NOTICE"]) {
        if (!existsSync(join(ROOT, f))) throw new Error(`the repository's ${f} is missing`);
      }
      this.emitFile({ type: "asset", fileName: NOTICES_FILE, source: renderNotices(title, workspaces) });
      this.emitFile({ type: "asset", fileName: "LICENSE.txt", source: readFileSync(join(ROOT, "LICENSE")) });
      this.emitFile({ type: "asset", fileName: "NOTICE.txt", source: readFileSync(join(ROOT, "NOTICE")) });
    },
  };
}
