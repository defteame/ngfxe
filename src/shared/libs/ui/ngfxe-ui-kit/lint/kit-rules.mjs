// SPDX-License-Identifier: MPL-2.0
// The design system's rules over a UI's sources (TS, TSX and CSS; `docs/architecture/ui.md#the-rules`):
//
// - No restyling of the kit: an element of a kit component (`@ngfxe/ui-kit/components/*`) takes layout classes only
//   (margin, flex and grid placement, its width in the layout, order, span; a Skeleton's size), never its size,
//   colour, border, radius, font or padding, and no `style`. A section's label is `SectionLabel`, never the
//   `section-label` class by hand.
// - No platform branch in a feature: the layout adapter (`useLayout`, `usePresentation`), `matchMedia`,
//   `innerWidth`/`innerHeight`, `visualViewport` and Tailwind's pointer and viewport variants (`pointer-coarse:`,
//   `any-pointer-*:`, `sm:` … `2xl:`, `max-sm:` …) belong to the kit's presentation components and the shells; a
//   feature lays itself out by container queries (`@sm:` …). A query of what the device can do (`display-mode`,
//   `prefers-*`; haptics' finger) is allowed in an environment module the caller names.
// - The shells choose the layout: `useShell` and `shellLayout` only in the caller's shells and layout module.
// - css, token and motion (`./token-rules.mjs`): no page's stylesheet selects a kit element by its marks; no value of
//   its own where a token belongs; no layout property transitioned or animated.
// - The type is its roles (`docs/architecture/ui.md#the-type`): sizes are tokens (`text-micro`, `-note`, `-body`,
//   `-field`, `-title`, `-section-title`, `-label`, `-card-title`, `-page-title`), never Tailwind's scale (`text-xs` …
//   `text-9xl`) or a size of its own (`text-[13px]`); no `leading-*`, no `tracking-*` but a title's `tracking-tight`; a
//   weight is a role's (`font-normal`, `font-medium`, `font-control`, `font-semibold` with `font-heading`), never
//   another (`font-bold`, `font-[550]`); a face is a token's (`font-sans`, `font-mono`, `font-heading`); no italic; no
//   `style` sets any of them.
//
// Today's findings are in the caller's baseline (a count per file and rule), which only shrinks: a file over its
// count, or not listed, is a finding, and so is a count above a file's findings (lower it). The type rule has no
// baseline: every finding counts.

import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { parseArgs } from "node:util";

import { styleFindings } from "./token-rules.mjs";

/** Classes a kit element may not take from a page: its size, colour, border, radius, font, padding, ring, shadow. Read
 *  of a class's own name, its variants taken off whatever they are (`hover:`, `@lg:`, `[&_x]:`, `has-[…]:`). */
const RESTYLE =
  /^-?(?:h|size|min-h|max-h|p|px|py|pt|pb|pl|pr|ps|pe|text|font|leading|tracking|rounded|border|bg|ring|shadow|outline|opacity)(?:-|$)/;
/** What stays allowed among those: a width in the layout is the page's (`w-full`), `text-left` and the like align. */
const ALLOWED = /^(?:text-(?:left|right|center|start|end)|border-0)$/;
/** A placeholder's size is the page's layout (the size of what is on its way): a Skeleton's height and size. */
const LAYOUT_SIZE = /^(?:h|size|min-h|max-h)-/;
const SIZED_BY_LAYOUT = new Set(["Skeleton"]);
/** Pointer and viewport variants: the presentation components' and the shells'. */
const PLATFORM_CLASS =
  /(?:^|\s|")(?:max-)?(?:sm|md|lg|xl|2xl|pointer-coarse|pointer-fine|pointer-none|any-pointer-[a-z]+):/g;
const PLATFORM_CODE = /\b(?:useLayout|usePresentation|matchMedia|innerWidth|innerHeight|visualViewport)\b/g;
/** A media query of the layout's (a size, a pointer, an orientation, a resolution): never a capability's. */
const LAYOUT_QUERY =
  /\b(?:(?:min-|max-)?(?:width|height)|pointer|any-pointer|hover|any-hover|orientation|resolution|aspect-ratio)\s*:/;
/** The layout chosen (the shells'): the app's shells and its layout module alone. */
const LAYOUT_CODE = /\b(?:useShell|shellLayout)\b/g;
/** The section label's class written by hand in a class list: `SectionLabel` is its one use. */
const LABEL_BY_HAND = /(?<=["'`\s])section-label(?=["'`\s])/g;
/** A class outside the type's tokens and roles, and what it is. */
const TYPE_RAW = [
  [/^text-(?:xs|sm|base|lg|[2-9]?xl)$/, "a size of Tailwind's own scale"],
  [/^text-\[(?:length:|[\d.]|calc\()/, "a size of its own"],
  [/^leading-/, "a line height apart from its size"],
  [/^tracking-(?!tight$)/, "a tracking apart from a title's"],
  [/^font-(?:thin|extralight|light|bold|extrabold|black)$/, "a weight outside the roles"],
  [/^font-\[(?:weight:|[\d.])/, "a weight of its own"],
  [/^font-(?:serif|\[)/, "a face outside the tokens"],
  [/^italic$/, "an italic (the type has none)"],
];
/** A `style` object's type (a size, a weight, a face, a line, a tracking, a slant) other than a token's variable. */
const TYPE_STYLE = /\b(fontSize|fontWeight|fontFamily|fontStyle|lineHeight|letterSpacing)\s*:\s*(?!["'`]var\(--)/g;

/** A class's own name, its variants (`hover:`, `[&_x]:`) and its `!` taken off. */
function baseClass(c) {
  let depth = 0;
  let at = -1;
  for (let i = 0; i < c.length; i++) {
    if (c[i] === "[") depth++;
    else if (c[i] === "]") depth--;
    else if (c[i] === ":" && depth === 0) at = i;
  }
  return c.slice(at + 1).replace(/^!|!$/g, "");
}

/** The type's findings in a source's code (its comments taken out): its strings' classes, and its `style` objects. */
function typeIn(code, rel) {
  const out = [];
  const lineOf = (i) => code.slice(0, i).split("\n").length;
  for (const m of code.matchAll(/"[^"\n]*"|'[^'\n]*'|`[^`]*`/g)) {
    const classes = m[0]
      .slice(1, -1)
      .split(/\s+/)
      .filter((c) => c !== "")
      .map(baseClass);
    for (const c of classes) {
      const raw = TYPE_RAW.find(([re]) => re.test(c));
      if (raw) out.push({ file: rel, line: lineOf(m.index), what: `${c} (${raw[1]})` });
    }
    if (classes.includes("font-semibold") && !classes.includes("font-heading"))
      out.push({ file: rel, line: lineOf(m.index), what: "font-semibold without font-heading (600 is a heading's)" });
  }
  for (const s of code.matchAll(/\bstyle=\{\{[\s\S]*?\}\}/g)) {
    for (const m of s[0].matchAll(TYPE_STYLE)) {
      out.push({ file: rel, line: lineOf((s.index ?? 0) + (m.index ?? 0)), what: `style ${m[1]}` });
    }
  }
  return out;
}

/** The type's findings in a UI's sources under `root` (the type rule): `{ file, line, what }` each. */
export function typeFindings(root) {
  const out = [];
  for (const p of walk(root)) {
    const rel = relative(root, p).split(sep).join("/");
    const code = readFileSync(p, "utf8")
      .replace(/\/\*[\s\S]*?\*\//g, "")
      .replace(/(^|[^:"'`])\/\/.*$/gm, "$1");
    out.push(...typeIn(code, rel));
  }
  return out;
}

/** The kit's own sources (its components, its gallery), held to the type's rule by a UI's check. */
export const KIT_SOURCES = join(import.meta.dirname, "..", "src");

function walk(d, out = []) {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(ts|tsx)$/.test(f) && !/\.test\.tsx?$/.test(f) && !f.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/** The kit's components a file imports, by their local names. */
function kitNames(src) {
  const names = new Set();
  for (const m of src.matchAll(/import\s*\{([^}]*)\}\s*from\s*["']@ngfxe\/ui-kit\/components\/[^"']+["']/g)) {
    for (const part of (m[1] ?? "").split(",")) {
      const n = part
        .trim()
        .split(/\s+as\s+/)
        .pop()
        ?.trim();
      if (n && /^[A-Z]/.test(n)) names.add(n);
    }
  }
  return names;
}

/** An opening tag's attributes from `<Name` on, to its end (`>` outside braces and strings). */
function tagAt(src, at) {
  let depth = 0;
  let q = null;
  for (let i = at; i < src.length; i++) {
    const c = src[i];
    if (q) {
      if (c === q && src[i - 1] !== "\\") q = null;
      continue;
    }
    // a comment in an attribute's code (a handler's): its words are no quote ("the camera's")
    if (c === "/" && src[i + 1] === "/") {
      const end = src.indexOf("\n", i);
      i = end < 0 ? src.length : end;
      continue;
    }
    if (c === "/" && src[i + 1] === "*") {
      const end = src.indexOf("*/", i + 2);
      i = end < 0 ? src.length : end + 1;
      continue;
    }
    if (c === '"' || c === "'" || c === "`") q = c;
    else if (c === "{") depth++;
    else if (c === "}") depth--;
    else if (c === ">" && depth === 0) return src.slice(at, i + 1);
  }
  return src.slice(at);
}

/** The class names an attribute list gives (`className="…"`, and the string literals inside `className={cn(…)}`). */
function classesOf(tag) {
  const out = [];
  const m = /\bclassName=(?:"([^"]*)"|\{([\s\S]*?)\}(?=\s+[a-zA-Z-]+=|\s*\/?>))/.exec(tag);
  if (!m) return out;
  const text = m[1] ?? (m[2] ?? "").match(/"[^"]*"|'[^']*'|`[^`]*`/g)?.join(" ") ?? "";
  for (const c of text.replace(/["'`]/g, " ").split(/\s+/)) if (c !== "") out.push(c);
  return out;
}

/**
 * Every finding in a UI's sources under `root`. `allowPlatform`: the folders a platform branch may live in; `shells`:
 * the folders that choose the layout (`useShell`, `shellLayout`); `env`: the environment modules, where a query of
 * what the device can do (`display-mode`, `prefers-*`, `forced-colors`; in a file marked `any`, any query: haptics'
 * finger) is not a platform branch.
 */
export function kitFindings(root, { allowPlatform = [], shells = [], env = [], kit = false } = {}) {
  const restyle = [];
  const platform = [];
  const layout = [];
  const type = typeFindings(root);
  const styled = styleFindings(root, { kit });
  for (const p of walk(root)) {
    const rel = relative(root, p).split(sep).join("/");
    const src = readFileSync(p, "utf8");
    const names = kitNames(src);
    for (const n of names) {
      for (const m of src.matchAll(new RegExp(`<${n}\\b`, "g"))) {
        const tag = tagAt(src, m.index ?? 0);
        const line = src.slice(0, m.index).split("\n").length;
        const bad = classesOf(tag).filter((c) => {
          const b = baseClass(c);
          return RESTYLE.test(b) && !ALLOWED.test(b) && !(SIZED_BY_LAYOUT.has(n) && LAYOUT_SIZE.test(b));
        });
        if (bad.length > 0) restyle.push({ file: rel, line, what: `<${n}> ${bad.join(" ")}` });
        if (/\bstyle=\{/.test(tag)) restyle.push({ file: rel, line, what: `<${n}> style` });
      }
    }
    const code = src.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
    for (const m of kit ? [] : code.matchAll(LABEL_BY_HAND)) {
      restyle.push({ file: rel, line: code.slice(0, m.index).split("\n").length, what: "section-label by hand" });
    }
    if (!shells.some((d) => rel.startsWith(d)) && !allowPlatform.some((d) => rel.startsWith(d))) {
      for (const m of code.matchAll(LAYOUT_CODE)) {
        layout.push({ file: rel, line: code.slice(0, m.index).split("\n").length, what: m[0] });
      }
    }
    if (allowPlatform.some((d) => rel.startsWith(d))) continue;
    const envOf = env.find((e) => e.file === rel);
    const lines = code.split("\n");
    for (const m of code.matchAll(PLATFORM_CODE)) {
      const line = code.slice(0, m.index).split("\n").length;
      if (envOf && m[0] === "matchMedia" && (envOf.any || !LAYOUT_QUERY.test(lines[line - 1] ?? ""))) continue;
      platform.push({ file: rel, line, what: m[0] });
    }
    for (const m of code.matchAll(PLATFORM_CLASS)) {
      platform.push({ file: rel, line: code.slice(0, m.index).split("\n").length, what: m[0].trim() });
    }
  }
  return { restyle, platform, layout, type, ...styled };
}

/** The rules with a baseline (a file's count; the list only shrinks), and what a finding of each is. */
export const RULES = ["restyle", "platform", "layout", "css", "token", "motion", "spacing", "height", "icon"];
const WHAT = {
  restyle: "a kit element restyled",
  platform: "a platform branch",
  layout: "the layout chosen outside the shells",
  css: "a kit element selected by a page's sheet",
  token: "a value where a token belongs",
  motion: "a layout property moved",
  spacing: "a space of its own",
  height: "a height of Tailwind's scale",
  icon: "an icon's size of its own",
  type: "the type outside its roles",
};

/** The findings against a baseline (`{ <rule>: { file: n } }`, each of `RULES`): the problems, and the counts. The
 *  type's findings have no baseline: each is a problem. */
export function checkKitRules(root, baseline, opts = {}) {
  const found = kitFindings(root, opts);
  const problems = [];
  const counts = { type: found.type.length };
  for (const f of found.type) problems.push(`${f.file}:${f.line}: the type outside its roles: ${f.what}`);
  for (const rule of RULES) {
    const by = {};
    for (const f of found[rule]) by[f.file] = (by[f.file] ?? 0) + 1;
    counts[rule] = found[rule].length;
    const base = baseline[rule] ?? {};
    for (const [file, n] of Object.entries(by)) {
      const allowed = base[file] ?? 0;
      if (n > allowed) {
        for (const f of found[rule].filter((x) => x.file === file))
          problems.push(`${file}:${f.line}: ${WHAT[rule]}: ${f.what} (${n} in the file, ${allowed} allowed)`);
      }
    }
    for (const [file, n] of Object.entries(base)) {
      if ((by[file] ?? 0) < n)
        problems.push(`${file}: ${rule} at ${by[file] ?? 0}, its baseline ${n}: lower it (the list only shrinks)`);
    }
  }
  return { problems, counts, found };
}

/**
 * A UI's `npm run kit`: its findings against its baseline, printed; `--write` writes today's counts as the baseline
 * (after a change that removes some). `name`: the UI's; `src`: its sources; `baseline`: its file
 * (`{ <rule>: { file: n } }`); the rest as `kitFindings` takes them.
 */
export function runKitRules({ name, src, baseline, ...opts }) {
  const given = existsSync(baseline) ? JSON.parse(readFileSync(baseline, "utf8")) : {};
  const { problems, counts, found } = checkKitRules(src, given, opts);
  if (parseArgs({ options: { write: { type: "boolean" } } }).values.write) {
    const out = {};
    for (const rule of RULES) {
      const o = {};
      for (const f of found[rule]) o[f.file] = (o[f.file] ?? 0) + 1;
      out[rule] = Object.fromEntries(Object.entries(o).sort());
    }
    writeFileSync(baseline, `${JSON.stringify(out, null, 2)}\n`);
    console.log(`kit: ${name}: the baseline written: ${RULES.map((r) => `${r} ${counts[r]}`).join(", ")}`);
    process.exit(0);
  }
  for (const p of problems) console.log(`kit: ${p}`);
  console.log(
    `kit: ${name}: ${RULES.map((r) => `${r} ${counts[r]}`).join(", ")}, type ${counts.type} (each held to its baseline: only shrinks; the type's none allowed); ${problems.length} problem(s)`,
  );
  process.exit(problems.length > 0 ? 1 : 0);
}
