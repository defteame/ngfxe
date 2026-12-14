// SPDX-License-Identifier: MPL-2.0
// The checks a theme passes before it is written out: completeness (a value for every token on each of its axes,
// nothing the contract does not name), neutral chrome (no chroma in a surface, text, line, fill or overlay, in either
// mode and under every hue), contrast (every pair the schema lists at its ratio, in both modes and under every hue),
// and the state steps (every hover and pressed step within its bounds, in both modes). A tinted shadow is a note, not
// an error.

import { chroma, contrast, over, parseColour, type Lab } from "./color.ts";
import {
  CHROMA_EPSILON,
  CONTRAST,
  HUES,
  MODES,
  NEUTRAL_ROLES,
  PRESS_PAST,
  STEPS,
  SURFACES,
  TOKEN_NAMES,
  TOKENS,
  type ModeId,
  type TokenName,
  type TokenSpec,
} from "./schema.ts";
import { withDefaults, type ThemeDefinition } from "./theme.ts";

/** What a check found: an error fails the theme, a note is printed. */
export interface Finding {
  readonly level: "error" | "note";
  readonly text: string;
}

/** The axis maps of a theme and the names each must hold. */
function axes(
  theme: ThemeDefinition,
): readonly (readonly [string, Readonly<Record<string, string | undefined>>, TokenName[], boolean])[] {
  const on = (pick: (s: TokenSpec) => boolean) => TOKEN_NAMES.filter((n) => pick(TOKENS[n]));
  return [
    ["light", theme.light, on((s) => s.axis === "mode"), true],
    ["dark", theme.dark, on((s) => s.axis === "mode"), true],
    ["comfortable", theme.comfortable, on((s) => s.axis === "density"), true],
    ["compact", theme.compact, on((s) => s.axis === "density"), true],
    ["touch", theme.touch, on((s) => s.axis === "density" && s.touch === true), true],
    ["fixed", theme.fixed, on((s) => s.axis === "fixed"), true],
    ["narrow", theme.narrow, on((s) => s.narrow === true), false],
    ["reduced", theme.reduced, on((s) => s.reduced === true), true],
  ];
}

/** Every token has its values (except those with a contract default), nothing else is given, and the theme's own hue
 *  is a preset. */
export function checkComplete(theme: ThemeDefinition): Finding[] {
  const out: Finding[] = [];
  for (const [axis, map, want, required] of axes(theme)) {
    const allowed = new Set<string>(want);
    for (const n of want) {
      const v = map[n];
      const own = (TOKENS[n] as TokenSpec).default !== undefined && v === undefined;
      if (required && !own && (v === undefined || v.trim() === ""))
        out.push({ level: "error", text: `${theme.id}: --${n} has no ${axis} value` });
    }
    for (const n of Object.keys(map))
      if (!allowed.has(n))
        out.push({ level: "error", text: `${theme.id}: --${n} is no ${axis} token of the contract` });
  }
  for (const hue of HUES) {
    const h = (theme.hues as Partial<ThemeDefinition["hues"]>)[hue];
    if (h === undefined) out.push({ level: "error", text: `${theme.id}: the hue ${hue} has no values` });
  }
  const own = withDefaults(theme).fixed["hue-default"];
  if (!(HUES as readonly (string | undefined)[]).includes(own))
    out.push({ level: "error", text: `${theme.id}: --hue-default is ${String(own)}, no preset (${HUES.join(", ")})` });
  out.push(...checkStage(theme));
  return out;
}

/** The theme states its stage's default (`ThemeDefinition.stage`): a default every phone shows, Minimal or Screen
 *  light, and the products that show Phone lights instead, each named once. */
export function checkStage(theme: ThemeDefinition): Finding[] {
  const stage = (theme as Partial<ThemeDefinition>).stage;
  if (stage === undefined) return [{ level: "error", text: `${theme.id}: states no stage default` }];
  const out: Finding[] = [];
  if (!["minimal", "dynamic"].includes(stage.default))
    out.push({ level: "error", text: `${theme.id}: the stage's default ${stage.default} is not minimal or dynamic` });
  if (!Array.isArray(stage.lights) || stage.lights.some((p) => typeof p !== "string" || p.trim() === ""))
    out.push({
      level: "error",
      text: `${theme.id}: the stage's Phone lights products are not a list of product names`,
    });
  else if (new Set(stage.lights).size !== stage.lights.length)
    out.push({ level: "error", text: `${theme.id}: the stage's Phone lights products name one twice` });
  return out;
}

/** The values a page has in one mode under one hue (what `var()` reads there): the mode's, the fixed ones, the hue's. */
function scope(theme: ThemeDefinition, mode: ModeId, hue: (typeof HUES)[number]): (name: string) => string | undefined {
  const h = theme.hues[hue];
  const hues: Record<string, string> = {
    "hue-light": h.light.fill,
    "hue-light-text": h.light.text,
    "hue-dark": h.dark.fill,
    "hue-dark-text": h.dark.text,
  };
  const m: Readonly<Record<string, string>> = theme[mode];
  const fixed: Readonly<Record<string, string>> = theme.fixed;
  return (name) => {
    const n = name.startsWith("--") ? name.slice(2) : name;
    return m[n] ?? hues[n] ?? fixed[n];
  };
}

/** Its colour in that scope, or null. */
function colourOf(name: string, get: (n: string) => string | undefined): Lab | null {
  const v = get(name);
  return v === undefined ? null : parseColour(v, get);
}

/** No chroma in the neutral roles, in either mode, under every hue. */
export function checkNeutral(given: ThemeDefinition): Finding[] {
  const theme = withDefaults(given);
  const out: Finding[] = [];
  for (const mode of MODES) {
    for (const hue of HUES) {
      const get = scope(theme, mode, hue);
      for (const n of TOKEN_NAMES) {
        const s: TokenSpec = TOKENS[n];
        if (s.kind !== "colour" || s.role === undefined || s.axis !== "mode") continue;
        const neutral = NEUTRAL_ROLES.includes(s.role);
        if (!neutral && s.role !== "shadow") continue;
        const c = colourOf(n, get);
        if (c === null) {
          if (neutral) out.push({ level: "error", text: `${theme.id} ${mode}: --${n} is no colour the check reads` });
          continue;
        }
        const k = chroma(c);
        if (k > CHROMA_EPSILON) {
          const text = `${theme.id} ${mode}${hue === HUES[0] ? "" : ` (${hue})`}: --${n} has chroma ${k.toFixed(4)}: the chrome is neutral`;
          if (neutral) out.push({ level: "error", text });
          else if (hue === HUES[0]) out.push({ level: "note", text });
        }
      }
    }
  }
  return out;
}

/** Whether a token's value reads the hue (`--hue-*`), itself or through the tokens it names. */
function readsHue(name: string, get: (n: string) => string | undefined, depth = 0): boolean {
  const v = get(name);
  if (v === undefined || depth > 16) return false;
  return [...v.matchAll(/var\(\s*--([\w-]+)/g)].some(
    ([, r = ""]) => r.startsWith("hue-") || readsHue(r, get, depth + 1),
  );
}

/** Every pair at its ratio, in both modes, under every hue; on a surface's ground with the surface's own tokens
 *  (`SURFACES`), and a pair held on the page's ground on every surface's grounds too. */
export function checkContrast(given: ThemeDefinition): Finding[] {
  const theme = withDefaults(given);
  const out: Finding[] = [];
  const surfaces: readonly (readonly [readonly string[], Readonly<Record<string, string>>])[] = Object.values(
    SURFACES,
  ).map((s) => [s.ground, s.tokens]);
  /** The tokens on a ground: its surface's where it is one's. */
  const on = (g: string): Readonly<Record<string, string>> => surfaces.find(([gs]) => gs.includes(g))?.[1] ?? {};
  for (const mode of MODES) {
    for (const hue of HUES) {
      const get = scope(theme, mode, hue);
      const page = colourOf("background", get);
      const where = `${theme.id} ${mode}${hue === HUES[0] ? "" : ` (${hue})`}`;
      const judge = (name: string, g: string, min: number) => {
        const text = colourOf(name, get);
        // a ground `top@…@base`: translucent fills laid one over the next (the tint over the well, a badge's tint over a
        // lit row on a card), then the page
        const layers: Lab[] = [];
        for (const n of g.split("@")) {
          const c = colourOf(n, get);
          if (c !== null) layers.push(c);
        }
        if (text === null || page === null || layers.length !== g.split("@").length) {
          out.push({ level: "error", text: `${theme.id} ${mode}: --${name} on --${g}: no colour to judge` });
          return;
        }
        const under = layers.reduceRight((acc, c) => over(c, acc), page);
        const ratio = contrast(over(text, under), under);
        if (ratio + 1e-9 < min)
          out.push({ level: "error", text: `${where}: --${name} on --${g} is ${ratio.toFixed(2)}:1, under ${min}:1` });
      };
      for (const pair of CONTRAST) {
        // the pairs that do not read the hue are judged once
        if (hue !== HUES[0] && ![pair.text, ...pair.ground].some((n) => readsHue(n, get))) continue;
        for (const g of pair.ground) judge(on(g)[pair.text] ?? pair.text, g, pair.min);
        if (!pair.ground.includes("background")) continue;
        for (const [grounds, tokens] of surfaces)
          for (const g of grounds) judge(tokens[pair.text] ?? pair.text, g, pair.min);
      }
    }
  }
  return out;
}

/** A disabled control's words at least this against their ground. */
const DISABLED_LEAST = 3;

/** Every state step (`STEPS`) within its bounds, in both modes: the step on each ground against the rest it
 *  replaces there; and a disabled control's words, dimmed, at `DISABLED_LEAST` or more. */
export function checkSteps(given: ThemeDefinition): Finding[] {
  const theme = withDefaults(given);
  const out: Finding[] = [];
  for (const mode of MODES) {
    const get = scope(theme, mode, HUES[0]);
    const page = colourOf("background", get);
    // a step in the hue (the primary action's, a chosen value's tint) in every hue a person can choose; the neutral
    // ones in the first
    for (const [s, hue] of STEPS.flatMap((s) =>
      (s.step.startsWith("primary") || s.step.startsWith("selected") ? HUES : [HUES[0]]).map((h) => [s, h] as const),
    )) {
      const inHue = scope(theme, mode, hue);
      const step = colourOf(s.step, inHue);
      const rest = s.rest === undefined ? null : colourOf(s.rest, inHue);
      for (const g of s.ground) {
        const ground = colourOf(g, inHue);
        if (step === null || ground === null || page === null || (s.rest !== undefined && rest === null)) {
          out.push({ level: "error", text: `${theme.id} ${mode}: --${s.step} on --${g}: no colour to judge` });
          continue;
        }
        const under = over(ground, page);
        const before = rest === null ? under : over(rest, under);
        const held = over(step, s.over === true ? before : under);
        const ratio = contrast(held, before);
        if (ratio + 1e-9 < s.min || ratio - 1e-9 > s.max)
          out.push({
            level: "error",
            text: `${theme.id} ${mode}${hue === HUES[0] ? "" : ` (${hue})`}: --${s.step}${s.rest ? ` for --${s.rest}` : ""} on --${g} is ${ratio.toFixed(3)}:1, outside ${s.min} to ${s.max}`,
          });
        if (s.past === undefined) continue;
        const hover = colourOf(s.past, inHue);
        const past = hover === null ? 0 : contrast(held, over(hover, s.over === true ? before : under));
        if (past + 1e-9 < PRESS_PAST)
          out.push({
            level: "error",
            text: `${theme.id} ${mode}${hue === HUES[0] ? "" : ` (${hue})`}: --${s.step} on --${g} is ${past.toFixed(3)}:1 past --${s.past}, under ${String(PRESS_PAST)}`,
          });
      }
    }
    // a disabled control's words at the theme's dimming: clearly lighter, still legible (3:1, large text's level)
    const dim = Number.parseFloat(get("opacity-disabled") ?? "");
    const words = colourOf("foreground", get);
    for (const g of ["background", "card", "popover"]) {
      const ground = colourOf(g, get);
      if (words === null || ground === null || page === null || !Number.isFinite(dim)) continue;
      const under = over(ground, page);
      const ratio = contrast(over({ ...words, alpha: words.alpha * dim }, under), under);
      if (ratio + 1e-9 < DISABLED_LEAST)
        out.push({
          level: "error",
          text: `${theme.id} ${mode}: --foreground disabled (${String(dim)}) on --${g} is ${ratio.toFixed(2)}:1, under ${String(DISABLED_LEAST)}:1`,
        });
    }
  }
  return out;
}

/** Every check. */
export function checkTheme(theme: ThemeDefinition): Finding[] {
  const complete = checkComplete(theme);
  if (complete.some((f) => f.level === "error")) return complete;
  return [...checkNeutral(theme), ...checkContrast(theme), ...checkSteps(theme)];
}
