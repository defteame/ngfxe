// SPDX-License-Identifier: MPL-2.0
// The server's boundary, held over the imports as they resolve, not as they read:
//
// - `server/` imports Node's own modules (`node:*`), its own folder and `src/model/**/*.ts`; a package only for its
//   types. Node runs it with the types stripped, so nothing else may load.
// - `src/model/` imports its own folder alone, each module by its `.ts` path; a package only for its types. Node loads
//   it as it is for the server, and the page bundles it.
// - Nothing in `src/` imports `server/`.
//
// A unit test (`*.test.ts`) of `server/` or `src/model/` is held to none of these. An exception is a row of the
// caller's list, with its reason; one that no import needs is a problem itself, so the list only shrinks.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, normalize, relative, sep } from "node:path";

/** The imports the rules allow, each with its reason. */
export const EXCEPTIONS = [
  {
    from: "server/main.ts",
    to: "vite",
    why: "`--dev` serves the page from its sources through Vite's middleware, loaded only then",
  },
  {
    from: "server/text.ts",
    to: "@ngfxe/host-web/text",
    why: "a thrown value's words from their home, a workspace module that imports nothing, which Node loads as it is",
  },
];

const SPEC =
  /(?:import|export)\s+(?:type\s+)?(?:[\w*{}\s,]+?\s+from\s+)?["']([^"']+)["']|import\(\s*["']([^"']+)["']\s*\)/g;
const TYPE_ONLY = /^\s*(?:import|export)\s+type\b/;

function walk(dir, out = []) {
  if (!existsSync(dir)) return out;
  for (const f of readdirSync(dir)) {
    if (f === "node_modules" || f === "dist") continue;
    const p = join(dir, f);
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(ts|tsx|mjs)$/.test(f) && !f.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/** A module's text without its comments, so an import named in a comment is not read as one. */
const code = (text) => text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:"'`\\])\/\/.*$/gm, "$1");

/**
 * The problems of the app at `root`, each `[kind, file, what]`, with the files read. `exceptions`: `{ from, to, why }`
 * rows, `from` a file relative to `root` and `to` an import as written.
 */
export function checkBoundary(root, exceptions = EXCEPTIONS) {
  const rel = (p) => relative(root, p).split(sep).join("/");
  const used = new Set();
  const excepted = (from, to) => {
    const k = exceptions.findIndex((x) => x.from === from && x.to === to);
    if (k >= 0) used.add(k);
    return k >= 0;
  };
  const problems = [];
  const files = [...walk(join(root, "server")), ...walk(join(root, "src"))];
  for (const f of files) {
    const r = rel(f);
    const test = /\.test\.tsx?$/.test(r);
    const zone = r.startsWith("server/") ? "server" : r.startsWith("src/model/") ? "model" : "src";
    for (const m of code(readFileSync(f, "utf8")).matchAll(SPEC)) {
      const spec = m[1] ?? m[2];
      if (spec === undefined) continue;
      const typeOnly = m[1] !== undefined && TYPE_ONLY.test(m[0]);
      const target = spec.startsWith(".") ? rel(normalize(join(dirname(f), spec))) : null;
      if (zone !== "server" && target?.startsWith("server/") === true) {
        problems.push(["server", r, `${spec}: src/ never imports server/`]);
        continue;
      }
      if (test || zone === "src") continue;
      const where = zone === "server" ? "server/" : "src/model/";
      if (target === null) {
        if (zone === "server" && spec.startsWith("node:")) continue;
        if (typeOnly || excepted(r, spec)) continue;
        problems.push(["package", r, `${spec}: ${where} takes a package's types alone`]);
        continue;
      }
      const real = existsSync(join(root, target)) && statSync(join(root, target)).isFile();
      if (zone === "server" && target.startsWith("server/")) continue;
      if (!target.startsWith("src/model/")) {
        problems.push([
          "boundary",
          r,
          `${spec}: ${where} imports ${zone === "server" ? "its own folder and src/model/" : "its own folder"} alone`,
        ]);
      } else if (!spec.endsWith(".ts") || !real) {
        problems.push(["path", r, `${spec}: a model module by its .ts path, which Node loads as it is`]);
      }
    }
  }
  exceptions.forEach((x, k) => {
    if (!used.has(k)) problems.push(["exception", x.from, `the exception for ${x.to} is no longer needed: remove it`]);
  });
  return { files: files.length, problems };
}

// run as a program (`npm run static`): the app's own tree
if (process.argv[1] !== undefined && import.meta.filename === process.argv[1]) {
  const { files, problems } = checkBoundary(join(import.meta.dirname, ".."));
  for (const [kind, file, what] of problems) console.error(`boundary: ${kind}: ${file}: ${what}`);
  console.log(`boundary: ${files} files; ${problems.length} problem(s)`);
  process.exitCode = problems.length === 0 ? 0 : 1;
}
