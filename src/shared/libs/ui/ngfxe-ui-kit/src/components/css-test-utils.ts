// SPDX-License-Identifier: MPL-2.0
// For the components' tests: the CSS Tailwind writes for a list of classes (its theme and utilities, with the kit's
// own variants and utilities), and a length the page would lay out from a CSS expression in either density
// (Monolith's sizes, the derived tokens' formulas from the token contract).

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

import { TOKENS } from "@ngfxe/ui-tokens/schema";
import { compile } from "tailwindcss";

const require = createRequire(import.meta.url);

/** The CSS Tailwind writes for `classes` with its own theme (its spacing, its container sizes) and the token contract
 *  (`bg-selected`, `h-control-sm` …), the kit's own variants (`pressed:`, `demo-hover:` …) and utilities
 *  (`auto-cols-words` …) known to it. */
export async function cssOf(classes: string[]): Promise<string> {
  const sheet = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8");
  const variants = sheet.match(/@custom-variant [\w-]+ \([^\n]*\);/g) ?? [];
  const utilities = sheet.match(/^@utility [\w-]+ \{.*?^\}/gms) ?? [];
  const c = await compile(
    [
      '@import "tailwindcss/theme";',
      '@import "tailwindcss/utilities";',
      '@import "@ngfxe/ui-tokens/contract.css";',
      ...variants,
      ...utilities,
    ].join("\n"),
    {
      base: ".",
      loadStylesheet: (id: string, base: string) => {
        const path = require.resolve(id.endsWith(".css") ? id : `${id}.css`);
        return Promise.resolve({ path, base, content: readFileSync(path, "utf8") });
      },
    },
  );
  return c.build(classes);
}

/** An element's classes, split. */
export const classesOf = (el: Element | null): string[] => (el?.getAttribute("class") ?? "").split(/\s+/);

/** The two densities' sizes a form's and a list's arithmetic reads (Monolith's), in px. */
export const DENSITY = {
  compact: {
    "--spacing-input": 32,
    "--spacing-control": 32,
    "--spacing-card": 44,
    "--spacing-row-y": 6,
    "--spacing-control-sm": 28,
    "--spacing-target": 28,
    "--spacing-finger": 44,
    "--spacing-icon-xs": 14,
    "--text-body--line-height": 20,
    "--text-note--line-height": 16,
    "--spacing-hit": 0,
    "--spacing": 4,
  },
  comfortable: {
    "--spacing-input": 44,
    "--spacing-control": 44,
    "--spacing-card": 56,
    "--spacing-row-y": 11,
    "--spacing-control-sm": 40,
    "--spacing-target": 44,
    "--spacing-finger": 44,
    "--spacing-icon-xs": 16,
    "--text-body--line-height": 22,
    "--text-note--line-height": 18,
    "--spacing-hit": 2,
    "--spacing": 4,
  },
} as const;

/** A length in px from a CSS expression (`calc`, `max`, `var`, px and rem), its variables the density's sizes, else a
 *  derived token's formula (the contract's default). */
export function lengthOf(expr: string, density: keyof typeof DENSITY): number {
  if (expr.trim() === "") throw new Error("no length");
  const sizes: Record<string, number> = DENSITY[density];
  let e = expr;
  for (let i = 0; i < 8 && e.includes("var("); i++) {
    e = e.replace(/var\((--[\w-]+)\)/g, (_m, name: string) => {
      if (name in sizes) return `${String(sizes[name])}px`;
      const spec = TOKENS[name.slice(2) as keyof typeof TOKENS] as { default?: string } | undefined;
      if (spec?.default === undefined) throw new Error(`no value for ${name}`);
      return `(${spec.default})`;
    });
  }
  return evaluate(e.replace(/calc\(/g, "("));
}

/** An expression of lengths (px, rem at 16 px, numbers) with + − × ÷, parentheses and `max(…)`, in px. */
function evaluate(src: string): number {
  const tokens = src.match(/max\(|\d*\.?\d+(?:px|rem)?|[-+*/(),]/g) ?? [];
  let at = 0;
  const next = () => tokens[at++] ?? "";
  const peek = () => tokens[at] ?? "";
  const atom = (): number => {
    const t = next();
    if (t === "(") {
      const v = sum();
      next();
      return v;
    }
    if (t === "max(") {
      const vs = [sum()];
      while (peek() === ",") {
        next();
        vs.push(sum());
      }
      next();
      return Math.max(...vs);
    }
    if (t === "-") return -atom();
    const n = parseFloat(t);
    if (Number.isNaN(n)) throw new Error(`not a length: ${src}`);
    return t.endsWith("rem") ? n * 16 : n;
  };
  const product = (): number => {
    let v = atom();
    while (peek() === "*" || peek() === "/") v = next() === "*" ? v * atom() : v / atom();
    return v;
  };
  const sum = (): number => {
    let v = product();
    while (peek() === "+" || peek() === "-") v = next() === "+" ? v + product() : v - product();
    return v;
  };
  return sum();
}
