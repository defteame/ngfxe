// SPDX-License-Identifier: MPL-2.0
// The rules over how a UI's sources style what they draw, beside `./kit-rules.mjs`'s
// (`docs/architecture/ui.md#the-rules`), counted per file and held to the caller's baseline, which only shrinks:
//
// - css: a stylesheet outside the kit selects a kit element by its marks (`[data-slot]`, `[data-variant]`).
// - token: a value of its own where a token belongs: a colour (Tailwind's palette, `text-red-500`; a hex, `rgb()`,
//   `oklch()` or `hsl()` in a class, a string or a stylesheet); an arbitrary value (`w-[3px]`, `[box-shadow:…]`),
//   except a grid template or a calculation over tokens; a z-index, duration, delay or easing (`z-50`, `duration-200`,
//   `ease-[…]`, `ease-linear`, `ease-in-out`); a focus ring's width or offset (`focus-visible:outline-2`,
//   `focus-visible:-outline-offset-2`, `outline-offset: -2px` in a `:focus-visible` rule), the tokens being
//   `--focus-width`, `--focus-offset`, `--focus-offset-apart` and `--focus-offset-inset`, including a box-shadow ring
//   under a focus variant (`focus-visible:ring-2`; a ring under no focus variant marks no focus); and `dark:`, since
//   modes are the tokens'; a colour mixed in a class (`[color-mix(…)]`) or at an opacity of its own (`bg-primary/15`),
//   a corner off the scale (a bare `rounded`, `rounded-[…]`), a shadow of Tailwind's scale (`shadow-sm`) and focus drawn
//   as a fill (`focus-visible:bg-…`). A custom property's own definition is not a finding.
// - motion: a transition or animation of a layout property (width, height, top, left, margin): `transition-all`,
//   `transition-[height]`, a `transition` or `transition-property` naming one, a style object's, or a `@keyframes`
//   that moves one.
// - spacing: an arbitrary padding, margin, gap or inset (`p-[5px]`, `gap-[7px]`, `top-[3px]`; a calculation over
//   tokens is fine), a style object's number (`{ padding: 6 }`), a stylesheet's length (`margin: 3px`).
// - height: a control's or row's height from Tailwind's scale (`h-9`, `min-h-10`, `size-8`, 24 px and up) where a
//   height token belongs (`h-control`, `h-control-sm`, `min-h-row-page`, `size-target` …).
// - icon: an icon size of its own (`size-4`, `h-3.5 w-3.5`, `[&_svg]:size-4`) where an icon token belongs
//   (`size-icon`, `size-icon-sm`, `size-icon-xs`).

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";

const PALETTE =
  "slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose";
const COLOUR_UTIL =
  "text|bg|border|border-[trblxyse]|ring|ring-offset|fill|stroke|from|to|via|outline|decoration|shadow|accent|caret|divide|placeholder";
const PALETTE_CLASS = new RegExp(`^(?:${COLOUR_UTIL})-(?:(?:${PALETTE})-\\d{2,3}|black|white)(?:/\\S+)?$`);
const COLOUR_LITERAL = /(?<![\w-])#[0-9a-fA-F]{3,8}\b|\b(?:rgba?|hsla?|oklch|oklab|lab|lch)\(/g;
const LAYOUT_PROPS = /\b(?:(?:min-|max-)?(?:width|height)|top|left|margin(?:-[a-z]+)?)\b/;

/** Whether a class is a focus ring a box shadow draws with a width (or an offset) of its own: a ring's number under a
 *  focus variant (`focus-visible:`, `focus-within:`, `group-focus-visible/…:`); the tokens' (`ring-(length:--focus-width)`)
 *  and a ring under no focus variant are none. */
function shadowFocusRing(c) {
  const { variants, base } = split(c);
  return /focus/.test(variants) && /^ring(?:-offset)?-(?:\d+(?:\.\d+)?|\[[\d.]+px\])$/.test(base);
}

/** A class's own name and its variants (`hover:`, `dark:`, `[&_x]:`), its `!` taken off. */
function split(c) {
  let depth = 0;
  let at = -1;
  for (let i = 0; i < c.length; i++) {
    if (c[i] === "[") depth++;
    else if (c[i] === "]") depth--;
    else if (c[i] === ":" && depth === 0) at = i;
  }
  return {
    variants: at < 0 ? "" : c.slice(0, at + 1),
    base: c
      .slice(at + 1)
      .replace(/^!|!$/g, "")
      .replace(/^-/, ""),
  };
}

/** Whether an arbitrary value is a token's (a calculation over tokens: it reads a `var(--…)`) or a grid's template. */
const tokenValue = (base) =>
  /var\(--|\(--/.test(base) || /^grid-(?:cols|rows)-\[/.test(base) || /^\[grid-template/.test(base);

/** Tailwind's spacing utilities (a padding, a margin, a gap, an inset). */
const SPACING_UTIL =
  /^(?:p[xytrblse]?|m[xytrblse]?|gap(?:-[xy])?|space-[xy]|inset(?:-[xy])?|top|right|bottom|left|start|end|scroll-[mp][xytrblse]?|indent)-\[/;

/** The spacing rule's finding for one class, or null. */
function spacingClass(c) {
  const { base } = split(c);
  // the screen's safe areas (`env(safe-area-inset-…)`) are the system's, not a space of the page's
  return SPACING_UTIL.test(base) && !tokenValue(base) && !/env\(/.test(base) ? `${c} (a space of its own)` : null;
}

/** The height rule's finding for one class, or null: a height of Tailwind's scale from 24 px (an icon's or a dot's
 *  below it). */
function heightClass(c) {
  const { variants, base } = split(c);
  if (/svg/.test(variants)) return null;
  const m = /^(?:(?:min-)?h|size)-(\d+(?:\.\d+)?)$/.exec(base);
  return m && Number(m[1]) >= 6 ? `${c} (a height of Tailwind's scale)` : null;
}

/** An icon's size of its own in a class (`size-4`, `h-3.5`, `w-3.5`): Tailwind's scale, or an arbitrary length. */
const ICON_SIZE = /^(?:size|h|w)-(?:\d+(?:\.\d+)?|\[[^\]]+\])$/;

/** A colour utility at an opacity of its own (`bg-primary/15`, `border-destructive/30`). */
const COLOUR_ALPHA =
  /^(?:bg|text|border(?:-[trblxyse])?|ring|outline|fill|stroke|decoration|divide|placeholder|caret|accent|from|via|to)-[a-z][a-z0-9-]*\/\d+$/;

/** A corner of its own: a bare `rounded`, an arbitrary one, or a size the scale has none of. */
const OWN_CORNER = /^rounded(?:-[trblse]{1,2})?(?:-\[.*\]|-(?:xs|2xl|3xl|4xl))?$/;

/** A shadow of Tailwind's scale, where the elevation tokens belong. */
const OWN_SHADOW = /^shadow(?:-(?:2xs|xs|sm|md|lg|xl|2xl|inner))?$/;

/** The token rule's finding for one class, or null. */
function tokenClass(c) {
  const { variants, base } = split(c);
  if (/(?:^|:)dark:/.test(variants) || variants.startsWith("dark:")) return "dark: (a mode is the tokens')";
  if (PALETTE_CLASS.test(base)) return "a colour of Tailwind's palette";
  if (/^z-(?:\d+|\[.*\])$/.test(base)) return "a z-index of its own";
  if (/^(?:duration|delay)-(?:\d+|\[.*\])$/.test(base)) return "a duration of its own";
  if (/^ease-(?:\[.*\]|linear|in-out)$/.test(base)) return "an easing of its own";
  if (/focus/.test(variants) && /^outline(?:-offset)?-\d+(?:\.\d+)?$/.test(base))
    return "a focus ring's width or offset of its own: its tokens' (--focus-width, --focus-offset, --focus-offset-apart, --focus-offset-inset)";
  if (/color-mix\(/.test(base)) return "a colour mixed of its own: a token names it";
  if (COLOUR_ALPHA.test(base)) return "a colour's opacity of its own: a token's tint or edge";
  if (OWN_CORNER.test(base)) return "a corner of its own: rounded-sm, -md, -lg, -xl or -full";
  if (OWN_SHADOW.test(base)) return "a shadow of its own: an elevation token's (shadow-menu, -overlay, -thumb)";
  if (/focus/.test(variants) && /^bg-/.test(base)) return "focus drawn as a fill: the ring is the focus";
  if (/\[/.test(base) && !tokenValue(base) && !SPACING_UTIL.test(base)) {
    if (/\[(?:#|rgb|hsl|oklch|color)/.test(base)) return "a colour of its own";
    if (/^\[[a-z-]+:/.test(base) || /^[a-z][a-z0-9-]*-\[/.test(base)) return "an arbitrary value";
  }
  return null;
}

/** The motion rule's finding for one class, or null. */
function motionClass(c) {
  const { base } = split(c);
  if (base === "transition-all") return "transition-all (a layout property among them)";
  if (/^transition-\[.*\]$/.test(base) && LAYOUT_PROPS.test(base.replace(/_/g, " ")))
    return `${base} (a layout property)`;
  return null;
}

/** The classes of a source's string literals, each with its line. */
function* classesOf(code) {
  for (const m of code.matchAll(/"[^"\n]*"|'[^'\n]*'|`[^`]*`/g)) {
    const line = code.slice(0, m.index).split("\n").length;
    for (const c of m[0].slice(1, -1).split(/\s+/)) if (c !== "") yield { c, line, text: m[0] };
  }
}

/** An icon's sizes of its own: the size classes on a lucide icon's element (`<XIcon className="size-4" />`), each with
 *  the line of its class. */
function* iconClassList(code) {
  for (const m of code.matchAll(
    /<[A-Z][A-Za-z0-9]*Icon\b[^>]*?className=(?:"([^"]*)"|\{\s*"([^"]*)"\s*\}|\{\s*`([^`]*)`\s*\})/g,
  )) {
    const at = m.index + m[0].indexOf("className");
    const line = code.slice(0, at).split("\n").length;
    for (const c of (m[1] ?? m[2] ?? m[3] ?? "").split(/\s+/))
      if (ICON_SIZE.test(split(c).base) && !tokenValue(split(c).base)) yield { c, line };
  }
}

/** A source's code with its comments taken out (an address's `//` kept). */
function code(text) {
  return text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:"'`])\/\/.*$/gm, "$1");
}

/** A style sheet's declarations outside custom properties' definitions, each with its line, and its selectors. */
function* declarations(css) {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));
  for (const m of text.matchAll(/([^{};]+)([{};])/g)) {
    const chunk = m[1];
    const line = text.slice(0, m.index + (chunk.length - chunk.trimStart().length)).split("\n").length;
    if (m[2] === "{") yield { kind: "selector", text: chunk.trim(), line };
    else if (chunk.trim() !== "") yield { kind: "declaration", text: chunk.trim(), line };
  }
}

function walk(d, out = []) {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (statSync(p).isDirectory()) walk(p, out);
    else if (/\.(ts|tsx|css)$/.test(f) && !/\.test\.tsx?$/.test(f) && !f.endsWith(".d.ts")) out.push(p);
  }
  return out;
}

/**
 * The findings of the rules in a UI's sources under `root`, by rule, each a list of `{ file, line, what }`. `kit`: the
 * sources are the kit's own (its stylesheets may select its elements).
 */
export function styleFindings(root, { kit = false } = {}) {
  const found = { css: [], token: [], motion: [], spacing: [], height: [], icon: [] };
  for (const p of walk(root)) {
    const file = relative(root, p).split(sep).join("/");
    const text = readFileSync(p, "utf8");
    if (p.endsWith(".css")) {
      let keyframes = false;
      let selector = "";
      for (const d of declarations(text)) {
        if (d.kind === "selector") {
          selector = d.text;
          keyframes = /^@keyframes\b/.test(d.text) || (keyframes && /^(?:from|to|[\d.]+%)/.test(d.text));
          if (!kit && /\[data-(?:slot|variant)\b/.test(d.text))
            found.css.push({ file, line: d.line, what: `${d.text.replace(/\s+/g, " ").slice(0, 90)}` });
          continue;
        }
        const [prop, ...rest] = d.text.split(":");
        const name = prop.trim();
        const value = rest.join(":");
        if (name.startsWith("--") || name.startsWith("@")) continue;
        if (COLOUR_LITERAL.test(value)) found.token.push({ file, line: d.line, what: `${name}: a colour of its own` });
        COLOUR_LITERAL.lastIndex = 0;
        if (name === "z-index" && /^\s*-?\d+\s*$/.test(value))
          found.token.push({ file, line: d.line, what: "z-index of its own" });
        // the keyboard's ring (a `:focus-visible` rule's outline): its width and offset the ring's tokens
        if (
          /(?<!\\):focus-visible\b/.test(selector) &&
          /^outline(?:-width|-offset)?$/.test(name) &&
          /(?<![\w.-])-?\d*\.?\d+px\b/.test(value.replace(/var\([^)]*\)/g, ""))
        )
          found.token.push({
            file,
            line: d.line,
            what: `${name}: a focus ring's width or offset of its own (its tokens')`,
          });
        if (
          /^(?:transition|animation)(?:-duration|-delay)?$/.test(name) &&
          /(?<![\w.-])(?!0*\.?0+m?s\b)\d*\.?\d+m?s\b/.test(value)
        )
          found.token.push({ file, line: d.line, what: `${name}: a duration of its own` });
        if (
          /^(?:transition|animation)(?:-timing-function)?$/.test(name) &&
          /cubic-bezier\(|\bease-in-out\b|\blinear\b/.test(value)
        )
          found.token.push({ file, line: d.line, what: `${name}: an easing of its own` });
        if (/^transition(?:-property)?$/.test(name) && (LAYOUT_PROPS.test(value) || /\ball\b/.test(value)))
          found.motion.push({ file, line: d.line, what: `${name}:${value.trim().slice(0, 60)}` });
        if (keyframes && LAYOUT_PROPS.test(name) && !/^(?:inset|translate|transform)/.test(name))
          found.motion.push({ file, line: d.line, what: `@keyframes moves ${name}` });
        if (
          !keyframes &&
          /^(?:padding|margin|gap|row-gap|column-gap|inset)(?:-[a-z-]+)?$/.test(name) &&
          !/var\(--/.test(value) &&
          /(?<![\w.-])(?!0+(?:\.0+)?(?:px|rem|em)?\b)\d*\.?\d+(?:px|rem|em)\b/.test(value)
        )
          found.spacing.push({ file, line: d.line, what: `${name}:${value.trim().slice(0, 40)} (a space of its own)` });
      }
      continue;
    }
    const src = code(text);
    const icons = new Set([...iconClassList(src)].map(({ c, line }) => `${line}:${c}`));
    for (const { c, line } of classesOf(src)) {
      const t = tokenClass(c);
      if (t) found.token.push({ file, line, what: `${c} (${t})` });
      const m = motionClass(c);
      if (m) found.motion.push({ file, line, what: m });
      const sp = spacingClass(c);
      if (sp) found.spacing.push({ file, line, what: sp });
      const h = heightClass(c);
      if (h && !icons.has(`${line}:${c}`)) found.height.push({ file, line, what: h });
      const { variants, base } = split(c);
      if (/svg/.test(variants) && ICON_SIZE.test(base) && !tokenValue(base))
        found.icon.push({ file, line, what: `${c} (the icons' size of their own)` });
      if (shadowFocusRing(c))
        found.token.push({
          file,
          line,
          what: `${c} (a focus ring of a box shadow, its width of its own: --focus-width's)`,
        });
    }
    for (const { c, line } of iconClassList(src))
      found.icon.push({ file, line, what: `${c} (an icon's size of its own)` });
    // a style object's own space (`style={{ padding: 6 }}`)
    for (const st of src.matchAll(/style=\{\{([^}]*)\}\}/g)) {
      for (const m of st[1].matchAll(
        /\b(padding|margin|gap|rowGap|columnGap|(?:padding|margin)(?:Top|Right|Bottom|Left|Inline|Block)(?:Start|End)?)\s*:\s*(-?\d*\.?\d+|["'`][^"'`]*\d(?:px|rem|em)[^"'`]*["'`])/g,
      )) {
        if (/^-?0*\.?0+$/.test(m[2]) || /var\(--|env\(/.test(m[2])) continue;
        found.spacing.push({
          file,
          line: src.slice(0, st.index + 8 + m.index).split("\n").length,
          what: `${m[1]}: ${m[2].slice(0, 30)} (a space of its own)`,
        });
      }
    }
    for (const m of src.matchAll(/"[^"\n]*"|'[^'\n]*'|`[^`]*`/g)) {
      // a colour in a string outside a class's arbitrary value (a canvas's, a style object's): one finding a string
      if (COLOUR_LITERAL.test(m[0].replace(/\[[^\]]*\]/g, "")))
        found.token.push({
          file,
          line: src.slice(0, m.index).split("\n").length,
          what: `${m[0].slice(0, 40)} (a colour of its own)`,
        });
      COLOUR_LITERAL.lastIndex = 0;
    }
    for (const m of src.matchAll(/\b(transition|transitionProperty)\s*:\s*(["'`][^"'`]*["'`])/g)) {
      if (LAYOUT_PROPS.test(m[2]) || /\ball\b/.test(m[2]))
        found.motion.push({
          file,
          line: src.slice(0, m.index).split("\n").length,
          what: `${m[1]}: ${m[2].slice(0, 50)}`,
        });
    }
  }
  return found;
}
