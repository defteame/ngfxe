// SPDX-License-Identifier: MPL-2.0
// The palette's reference, written from a theme (`docs/architecture/palette.md` for the shipped one, by `npm run
// gen`): its neutral scale and tones as OKLCH, every pair `CONTRAST` holds at its ratio on each of its grounds, and
// every state step `STEPS` holds, in both modes. The numbers are the checks' own (`./check.ts`: sRGB composites, WCAG
// 2's ratio), so the page and the checks cannot disagree.

import { contrast, labToLinear, linearToSrgb, over, parseColour, type Lab } from "./color.ts";
import { CONTRAST, HUES, MODES, PRESS_PAST, STEPS, SURFACES, type ModeId } from "./schema.ts";
import { withDefaults, type ThemeDefinition } from "./theme.ts";

/** The neutral tokens in the scale's order, with each one's job. */
const NEUTRALS: readonly [string, string][] = [
  ["menu-well", "sunken: the running phone's menu well, the stage floor"],
  ["background", "the page"],
  ["card", "raised: a card, a control on the well"],
  ["popover", "floating: a menu, a popover, a tooltip, a dialog, a sheet"],
  ["border", "the hairline: a divider, a container's or a card's edge"],
  ["edge", "a floating surface's edge; the hairline at 2x; a card's edge under the pointer (`--card-edge-hover`)"],
  ["edge-hover", "the strong line: a line tab's line under the pointer, a sheet's grip"],
  ["faint-foreground", "the control edge (a field's, a check's, at 3:1) and a faint mark"],
  ["muted-foreground", "secondary words (4.5:1)"],
  ["foreground", "the words"],
];

/** The tones and the hue, with their derived variants. */
const TONES: readonly string[] = [
  "primary",
  "primary-tint",
  "primary-edge",
  "selected",
  "selected-border",
  "selected-card",
  "selected-popover",
  "destructive",
  "destructive-tint",
  "destructive-edge",
  "success",
  "success-tint",
  "success-edge",
  "warning",
  "warning-tint",
  "warning-edge",
];

/** The fills laid over a ground: the tint and the state steps. */
const STEP_FILLS: readonly string[] = [
  "tint",
  "tint-hover",
  "tint-pressed",
  "hover",
  "pressed",
  "card-hover",
  "card-pressed",
  "track-hover",
  "menu-hover",
  "menu-pressed",
  "thumb",
  "nav-current",
];

function scope(theme: ThemeDefinition, mode: ModeId): (name: string) => string | undefined {
  const h = theme.hues[HUES[0]];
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

/** A colour as `oklch(L C H)` (and its alpha below 1), from the checks' own reading. */
function oklch(c: Lab): string {
  const C = Math.hypot(c.a, c.b);
  const H = C < 1e-4 ? 0 : ((Math.atan2(c.b, c.a) * 180) / Math.PI + 360) % 360;
  const body = `${c.l.toFixed(3)} ${C.toFixed(3)} ${H.toFixed(0)}`;
  return c.alpha < 0.999 ? `oklch(${body} / ${(c.alpha * 100).toFixed(1)}%)` : `oklch(${body})`;
}

/** A colour as sRGB hex, opaque on `under` where it has an alpha. */
function hex(c: Lab, under: Lab): string {
  const o = c.alpha < 1 ? over(c, under) : c;
  return `#${labToLinear(o)
    .map((v) =>
      Math.round(Math.min(1, Math.max(0, linearToSrgb(Math.min(1, Math.max(0, v))))) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

const fmt = (r: number) => `${r.toFixed(2)}:1`;

/** The reference page for a theme. */
export function compilePalette(given: ThemeDefinition): string {
  const theme = withDefaults(given);
  const out: string[] = [];
  out.push(
    "<!-- Written by `npm run gen` (src/shared/libs/ui/ngfxe-ui-tokens/src/palette.ts) from the themes: edit them, not this page. -->",
    "",
    `# The palette: ${theme.name}`,
    "",
    "The numbers the theme checks hold (`@ngfxe/ui-tokens`'s `check.ts`): colours read as the browser draws them, a",
    "translucent fill composited on its ground in sRGB, ratios as WCAG 2 has them. Why the palette is so is in",
    "[ui.md](ui.md#the-palette).",
    "",
  );
  for (const mode of MODES) {
    const get = scope(theme, mode);
    const col = (n: string): Lab | null => {
      const v = get(n);
      return v === undefined ? null : parseColour(v, get);
    };
    const page = col("background");
    if (page === null) continue;
    out.push(`## ${mode === "light" ? "Light" : "Dark"}`, "", "### The neutral scale", "");
    out.push("| Token | Its job | OKLCH | sRGB |", "|---|---|---|---|");
    for (const [n, job] of NEUTRALS) {
      const c = col(n);
      if (c !== null) out.push(`| \`--${n}\` | ${job} | ${oklch(c)} | ${hex(c, page)} |`);
    }
    out.push("", "### The fills laid over a ground", "");
    out.push("| Token | OKLCH | On the page | On a card | On a dialog |", "|---|---|---|---|---|");
    for (const n of STEP_FILLS) {
      const c = col(n);
      const card = col("card");
      const pop = col("popover");
      if (c === null || card === null || pop === null) continue;
      out.push(`| \`--${n}\` | ${oklch(c)} | ${hex(c, page)} | ${hex(c, card)} | ${hex(c, pop)} |`);
    }
    out.push("", "### The hue and the tones", "");
    out.push(`The hue as shipped (${HUES[0]}); every other preset is held to the same pairs.`, "");
    out.push("| Token | OKLCH | On the page |", "|---|---|---|");
    for (const n of TONES) {
      const c = col(n);
      if (c !== null) out.push(`| \`--${n}\` | ${oklch(c)} | ${hex(c, page)} |`);
    }
    out.push("", "### Contrast", "");
    out.push("Each pair on each of its grounds, the ground itself laid on the page. A pair on the page is held on the");
    out.push("menu's well too, with the well's own tokens.", "");
    out.push("| Words or line | Ground | Ratio | Least |", "|---|---|---|---|");
    const surfaces = Object.values(SURFACES).map((s) => [s.ground, s.tokens] as const);
    const row = (text: string, g: string, min: number, tokens: Readonly<Record<string, string>> = {}) => {
      const name = tokens[text] ?? text;
      const t = col(name);
      // a ground `top@…@base`: translucent fills laid one over the next, then the page
      const names = g.split("@");
      const layers: Lab[] = [];
      for (const n of names) {
        const c = col(n);
        if (c !== null) layers.push(c);
      }
      if (t === null || layers.length !== names.length) return;
      const under = layers.reduceRight((acc, c) => over(c, acc), page);
      const r = contrast(over(t, under), under);
      const shown = name === text ? `\`--${text}\`` : `\`--${name}\` (for \`--${text}\`)`;
      const where = names.map((n) => `\`--${n}\``).join(" over ");
      out.push(`| ${shown} | ${where} | ${fmt(r)} | ${min}:1 |`);
    };
    for (const pair of CONTRAST) {
      for (const g of pair.ground) row(pair.text, g, pair.min);
      if (!pair.ground.includes("background")) continue;
      for (const [grounds, tokens] of surfaces) for (const g of grounds) row(pair.text, g, pair.min, tokens);
    }
    // a disabled control: its words at the theme's dimming, clearly lighter and still legible
    const dim = Number.parseFloat(get("opacity-disabled") ?? "1");
    const words = col("foreground");
    const muted = col("muted-foreground");
    if (words !== null && muted !== null && Number.isFinite(dim)) {
      out.push("", "### Disabled", "");
      out.push(`A control that cannot act, at ${String(Math.round(dim * 100))} %: its words against its ground.`, "");
      out.push("| Words | Ground | Ratio |", "|---|---|---|");
      for (const [n, c] of [
        ["--foreground", words],
        ["--muted-foreground", muted],
      ] as const)
        for (const g of ["background", "card", "popover"]) {
          const gr = col(g);
          if (gr === null) continue;
          const under = over(gr, page);
          out.push(
            `| \`${n}\` at ${String(Math.round(dim * 100))} % | \`--${g}\` | ${fmt(contrast(over({ ...c, alpha: dim }, under), under))} |`,
          );
        }
    }
    out.push("", "### The state steps", "");
    out.push(
      "A state's fill on each ground against the rest it replaces (or lies over); hover is held between 1.12 and 1.18:1,",
      `a held step at least ${String(PRESS_PAST)}:1 past its hover (what a click shows under a mouse).`,
      "",
    );
    out.push("| Step | Its rest | Ground | Ratio | Held | Past its hover |", "|---|---|---|---|---|---|");
    for (const s of STEPS) {
      const step = col(s.step);
      const rest = s.rest === undefined ? null : col(s.rest);
      for (const g of s.ground) {
        const gr = col(g);
        if (step === null || gr === null) continue;
        const under = over(gr, page);
        const before = rest === null ? under : over(rest, under);
        const held = over(step, s.over === true ? before : under);
        const r = contrast(held, before);
        const restWords =
          s.rest === undefined ? "the ground" : `\`--${s.rest}\`${s.over === true ? ", the step over it" : ""}`;
        const hover = s.past === undefined ? null : col(s.past);
        const past =
          hover === null
            ? ""
            : `${fmt(contrast(held, over(hover, s.over === true ? before : under)))} past \`--${s.past ?? ""}\``;
        out.push(`| \`--${s.step}\` | ${restWords} | \`--${g}\` | ${fmt(r)} | ${s.min} to ${s.max} | ${past} |`);
      }
    }
    out.push("");
  }
  return `${out.join("\n").trimEnd()}\n`;
}
