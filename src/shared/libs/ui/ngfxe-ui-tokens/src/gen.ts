// SPDX-License-Identifier: MPL-2.0
// `npm run gen`: the generated files, written from the schema and the themes: the kit's contract
// (`generated/contract.css`) and each app's (`contract.<app>.css`: `EXTS`), the token names
// (`generated/names.ts`); for each theme package beside this one (`../ngfxe-theme-<id>`) its CSS on the root and
// scoped (`generated/theme.css`, `generated/theme.scoped.css`) and its facts (`generated/meta.ts`); and the default
// theme's background as the desktop programs' window background (`ground.rs` beside each `look.rs`) and its palette's
// reference (`docs/architecture/palette.md`, `./palette.ts`). A theme that
// fails a check (`./check.ts`) is refused with its errors; notes are printed.
//
//   node src/gen.ts [--check]
//
// `--check` writes nothing: it fails when a generated file is not what the schema and the themes make (a package's
// `npm run check` runs it).

import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { checkTheme } from "./check.ts";
import { compileContract, compileGround, compileMeta, compileNames, compileTheme } from "./compile.ts";
import { compilePalette } from "./palette.ts";
import { EXTS } from "./schema.ts";
import type { ThemeDefinition } from "./theme.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const PKG = join(HERE, "..");
const LIBS = join(PKG, "..");
const SRC = join(LIBS, "..", "..", "..");

/** The desktop programs' window background, beside each `look.rs`. */
export const GROUNDS = [
  join(SRC, "emulator", "apps", "ngfxe-desktop", "src", "ground.rs"),
  join(SRC, "firmware-tools", "apps", "ngfxe-fw-studio", "src", "shell", "ground.rs"),
];

/** The shipped theme's palette reference (`./palette.ts`). */
export const PALETTE = join(SRC, "..", "docs", "architecture", "palette.md");

/** The theme packages beside this one, by folder: `ngfxe-theme-<id>`, each with its definition in `src/index.ts`. */
export function themeFolders(): string[] {
  return readdirSync(LIBS)
    .filter((d) => d.startsWith("ngfxe-theme-") && existsSync(join(LIBS, d, "src", "index.ts")))
    .sort()
    .map((d) => join(LIBS, d));
}

/** A theme package's definition. */
export async function loadTheme(folder: string): Promise<ThemeDefinition> {
  const mod = (await import(pathToFileURL(join(folder, "src", "index.ts")).href)) as { default: ThemeDefinition };
  return mod.default;
}

/** Every generated file: its path and what it must hold. */
export async function outputs(): Promise<{ files: Map<string, string>; notes: string[]; errors: string[] }> {
  const files = new Map<string, string>();
  const notes: string[] = [];
  const errors: string[] = [];
  files.set(join(PKG, "generated", "contract.css"), compileContract());
  for (const ext of EXTS) files.set(join(PKG, "generated", `contract.${ext}.css`), compileContract(ext));
  files.set(join(PKG, "generated", "names.ts"), compileNames());
  for (const folder of themeFolders()) {
    const theme = await loadTheme(folder);
    const want = `ngfxe-theme-${theme.id}`;
    if (!folder.endsWith(want)) errors.push(`${folder}: its theme's id is ${theme.id}; its folder must be ${want}`);
    for (const f of checkTheme(theme)) (f.level === "error" ? errors : notes).push(f.text);
    files.set(join(folder, "generated", "theme.css"), compileTheme(theme, { scope: "root" }));
    files.set(join(folder, "generated", "theme.scoped.css"), compileTheme(theme, { scope: "scoped" }));
    files.set(join(folder, "generated", "meta.ts"), compileMeta(theme));
    if (theme.id === "default") {
      for (const g of GROUNDS) files.set(g, compileGround(theme));
      files.set(PALETTE, compilePalette(theme));
    }
  }
  return { files, notes, errors };
}

async function main(): Promise<void> {
  const check = parseArgs({ options: { check: { type: "boolean" } } }).values.check === true;
  const { files, notes, errors } = await outputs();
  for (const n of notes) console.warn(`gen: note: ${n}`);
  if (errors.length > 0) {
    for (const e of errors) console.error(`gen: error: ${e}`);
    process.exit(1);
  }
  const stale: string[] = [];
  for (const [path, text] of files) {
    const now = existsSync(path) ? readFileSync(path, "utf8") : null;
    if (now === text) continue;
    if (check) stale.push(path);
    else {
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, text);
      console.warn(`gen: wrote ${path}`);
    }
  }
  if (stale.length > 0) {
    for (const s of stale) console.error(`gen: ${s} is not what the schema and the themes make: run \`npm run gen\``);
    process.exit(1);
  }
  console.warn(`gen${check ? " --check" : ""}: ok (${files.size} files)`);
}

if (process.argv[1] !== undefined && pathToFileURL(process.argv[1]).href === import.meta.url) await main();
