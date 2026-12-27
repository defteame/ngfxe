// SPDX-License-Identifier: MPL-2.0
// The visual detectors: what a page draws wrong, found in the page itself (each shot of `./matrix.mjs`), each finding a
// rule, the element (its marks, words, parents and box) and what is wrong. The rules are `VISUAL_RULES`; their limits:
// - `truncated`: texts of 20 characters at most; `scrollbar`: also one for 4 px or less, and a page that scrolls
//   sideways; `edge`: what is in sight alone (the words past a line's ellipsis aside), and a scroller's own edge,
//   scrolled there, aside;
// - `ring`: cut by a clipping ancestor (unless it keeps the ring in view: the kit's `data-focus-room`), or never drawn
//   (an outline whose style stays none); `double`: the ring a control's focus-visible rules give it (the winning one by
//   layer, specificity and order) standing off its own line at rest (a border or an inset line not its fill's), where
//   it would draw two lines, not covering it;
// - `icon`: the icon tokens (`--spacing-icon`, `-icon-sm`, `-icon-xs`); `spacing`: 2 px steps to 16, then 4 px steps,
//   and the spacing tokens; `align`: 1 to 4 px apart; `inset`: start against end, and a card's, row's or menu's top
//   against bottom;
// - `surface`: a side with no border, shadow, hairline pseudo-element or facing border of its neighbour;
// - `bar`: each item where it is drawn, not where it is laid out; the one rule that fails the matrix's run, since an
//   overlap in the bar is a defect a person sees;
// - `contrast`: colours composited through the fills and opacities under the text, a disabled control's text aside;
//   `boundary`: fields (input, select, check, radio, switch, a radio card's radio) and checked or selected states,
//   the fill counted where no edge is; a segmented control's segments are told by their words;
// - `target`: under a coarse pointer, with the hit band; a check's or radio's row label is its own;
// - `form-row`: in two columns the first lines within 0.5 px; stacked, the label 6 px above the control's edge;
// - `marks`: "Live" or "Fixed" in a configuration, "On restart" where nothing runs, a legend of the marks.
// - `ring-gap`: a control given the keyboard's focus in the shot matrix's state strips and walks
//   (`./matrix-states.mjs`, `tools/browser/strips.mjs`), where it draws its own edge: a ring outside it with a gap between, or against it in
//   another colour, is two lines (`ringGap`, from its computed style as it is focused; `double` reads the rules);
// - `hover-step`: from two pictures of a control, at rest and under the pointer (`hoverStep`, the strips' and the
//   walks'): nothing changes, a fill steps outside the tokens' hover band (1.12 to 1.18:1, `HOVER`), or only a little
//   of it changes, and faintly.
//
// Few false findings: the phone itself, what only assistive technology reads, hidden elements and the gallery's
// swatches are no page's; an element's finding is reported once a page; a scroller scrolled to its edge, a page's fold
// and an overlay under another overlay are no defect. `visualChecks` runs in the page (`VISUAL_CHECKS`) and changes
// nothing.

/** The rules and what each says. */
export const VISUAL_RULES = {
  clip: "text clipped or spilling out of its box",
  truncated: "a short text cut to an ellipsis",
  scrollbar: "a scrollbar where the content fits",
  edge: "against the window's edge",
  ring: "a focus ring clipped, or never drawn",
  double: "a focus ring beside a control's own line: two lines",
  heights: "controls in a row of different heights",
  icon: "an icon outside the icon sizes",
  spacing: "a gap or a margin off the scale",
  align: "peers' edges or text misaligned",
  inset: "uneven padding inside a card, row, sheet, dialog or menu",
  states: "a hover or pressed state missing",
  z: "an overlay under the page",
  surface: "a surface meeting another with no edge drawn",
  bar: "an item of the status bar drawn over another, or past the bar's end",
  contrast: "text under 4.5:1 against its ground (3:1 when large)",
  boundary: "a field's edge or a state's cue under 3:1 against its ground",
  target: "under a finger, a target smaller than 44 × 44 px",
  "form-row": "a settings row's label out of line with its control",
  marks: "a kind's mark where it informs nothing",
  "panel-head": "a panel's head line doubled, or off the rail's",
  fit: "the stage scrolls sideways with the phone at Fit",
  "ring-gap": "a focused control's own edge and its ring drawn as two lines",
  "hover-step": "a hover that shows nothing, or too faint a step",
};

/** WCAG's contrast ratio of two opaque sRGB colours, `[r, g, b]` of 0 to 255 each. Self-contained: it runs in the page
 *  too (`VISUAL_CHECKS`). */
export function contrastRatio(a, b) {
  const lin = (v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const lum = ([r, g, bl]) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(bl);
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** How far a control's own focus ring reaches outside its box, px, from its classes: an outline's width (1 if unnamed)
 *  past its offset, or a ring's width, each a Tailwind number (`outline-2`, `outline-offset-2`, `ring-2`) or a token
 *  (`outline-(length:--focus-width)`, `outline-offset-(--focus-offset)`, `ring-(length:--focus-width)`) read by
 *  `token(name)` where the control stands. Null for a ring drawn inside (a negative offset), 0 where none is drawn. */
export function ringReach(cls, token) {
  const len = (num, name) => (num !== undefined ? Number(num) : parseFloat(token(name)) || 0);
  const o = /focus-visible:(-?)outline-offset-(?:(\d+)\b|\((--[\w-]+)\))/.exec(cls);
  const offset = o ? len(o[2], o[3]) * (o[1] === "-" ? -1 : 1) : 0;
  if (offset < 0) return null;
  let ring = 0;
  if (/focus-visible:outline/.test(cls)) {
    const w = /focus-visible:outline-(?:(\d+)\b|\(length:(--[\w-]+)\))/.exec(cls);
    ring = (w ? len(w[1], w[2]) : 1) + offset;
  }
  const rg = /focus-visible:ring-(?:\[(\d+)px\]|(\d+)\b|\(length:(--[\w-]+)\))/.exec(cls);
  if (rg) ring = Math.max(ring, len(rg[1] ?? rg[2], rg[3]));
  return ring;
}

/** Whether a focus ring at `offset` px (its outline's offset) stands beside a control's own line `line` px wide (0:
 *  none) rather than over it: two lines. A ring on the edge (`--focus-offset`, minus the line's width) covers it; what
 *  it leaves of the line must reach past half a device pixel (`dpr`), since an outline's offset is drawn on whole
 *  device pixels and a 1 px line at 1.5x is a pixel and a half. */
export function ringBeside(offset, line, dpr = 1) {
  return line * dpr >= 0.5 && (line + offset) * dpr > 0.5 + 1e-6;
}

/** The strips' rules (`tools/browser/strips.mjs`): ring-gap, and hover-step with its band. */
export { HOVER, hoverStep, ringGap } from "../../../../../tools/browser/strips.mjs";

/** The bar rule's geometry: `items` are the status bar's items in order, each `{ name, box }` (where it is drawn,
 *  `{ left, top, right, bottom }`); `bar` is the bar's box (`left`, `right`) and `end` what joins its end (a box, or
 *  null). Returns each item drawn over a later one, past either end, or over `end` by more than `slack` px:
 *  `{ item, detail }`, `item` its index. Self-contained, for the page too (`VISUAL_CHECKS`). */
export function barOverlaps(items, bar, end = null, slack = 0.5) {
  const found = [];
  const r1 = (v) => Math.round(v * 10) / 10;
  const over = (a, b) => [
    Math.min(a.right, b.right) - Math.max(a.left, b.left),
    Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top),
  ];
  items.forEach((a, i) => {
    for (const b of items.slice(i + 1)) {
      const [w, h] = over(a.box, b.box);
      if (w > slack && h > slack)
        found.push({ item: i, detail: `"${a.name}" drawn over "${b.name}" by ${r1(w)} × ${r1(h)} px` });
    }
    if (a.box.right - bar.right > slack)
      found.push({ item: i, detail: `"${a.name}" drawn ${r1(a.box.right - bar.right)} px past the bar's end` });
    if (bar.left - a.box.left > slack)
      found.push({ item: i, detail: `"${a.name}" drawn ${r1(bar.left - a.box.left)} px past the bar's start` });
    if (end !== null) {
      const [w, h] = over(a.box, end);
      if (w > slack && h > slack)
        found.push({ item: i, detail: `"${a.name}" drawn over what joins the bar's end by ${r1(w)} × ${r1(h)} px` });
    }
  });
  return found;
}

/** The detectors, in the page: findings `{ rule, el, box, detail }`. `reach`, `overlaps` and `ratio` are `ringReach`,
 *  `barOverlaps` and `contrastRatio`, handed in by the page's script (`VISUAL_CHECKS`). */
/** The window's left and right edges a text's box stands against (`box`: its `left` and `right`), in sight: what of it
 *  the boxes clipping it leave (`clips`: its ancestors that hide their overflow across, a line cut to an ellipsis among
 *  them), in a window `width` wide. None where it stands clear of both; null where nothing of it is in sight. */
export function sideEdges(box, clips, width) {
  let { left, right } = box;
  for (const c of clips) {
    left = Math.max(left, c.left);
    right = Math.min(right, c.right);
  }
  if (right - left < 0.5) return null;
  const sides = [];
  if (left < 1) sides.push(left < -0.5 ? "left (cut)" : "left");
  if (right > width - 1) sides.push(right > width + 0.5 ? "right (cut)" : "right");
  return sides;
}

export function visualChecks(
  reach = ringReach,
  overlaps = barOverlaps,
  ratio = contrastRatio,
  edgesOf = sideEdges,
  beside = ringBeside,
) {
  const root = document.documentElement;
  const W = root.clientWidth;
  const H = root.clientHeight;
  const rootPx = parseFloat(getComputedStyle(root).fontSize) || 16;
  const round = (v) => Math.round(v * 10) / 10;
  const px = (v) => {
    const t = (v || "").trim();
    if (t === "" || t === "normal" || t === "auto") return 0;
    return t.endsWith("rem") ? parseFloat(t) * rootPx : parseFloat(t);
  };
  const out = [];
  const seen = new Set();
  const SKIP =
    "[data-phone-keys], [data-scene-host], [aria-hidden='true'], .sr-only, [data-audit='skip'], [data-gallery-section='Colours'], [inert]";
  /** The toast library's own boxes: their spacing and insets are its own (the kit styles the toast it draws). */
  const LIBRARY = "[data-sonner-toaster] *:not([data-sonner-toast])";
  const skip = (el) => el.closest(SKIP) !== null;
  const css = (el) => getComputedStyle(el);
  const shown = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2 || r.bottom <= 0 || r.right <= 0 || r.top >= H || r.left >= W) return false;
    if (typeof el.checkVisibility === "function")
      return el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
    const s = css(el);
    return s.visibility !== "hidden" && s.display !== "none" && Number(s.opacity) > 0.05;
  };
  const words = (el) =>
    (el.getAttribute("aria-label") || el.getAttribute("title") || el.textContent || "")
      .trim()
      .replace(/\s+/g, " ")
      .slice(0, 40);
  const MARKS = ["data-slot", "role", "data-section", "data-item", "data-menu", "data-config-section", "data-product"];
  const tag = (el) => {
    let t = el.tagName.toLowerCase();
    for (const a of MARKS) {
      const v = el.getAttribute(a);
      if (v) {
        t += `[${a}=${v}]`;
        break;
      }
    }
    return t;
  };
  const describe = (el) => {
    const path = [];
    for (let e = el.parentElement; e && e !== document.body && path.length < 2; e = e.parentElement) {
      const label = e.getAttribute("aria-label");
      if (MARKS.some((a) => e.hasAttribute(a)) || label || /^(ASIDE|HEADER|FOOTER|MAIN|NAV|SECTION)$/.test(e.tagName))
        path.unshift(tag(e) + (label ? `[aria-label="${label.slice(0, 24)}"]` : ""));
    }
    const w = el === root ? "" : words(el);
    return [...path, tag(el)].join(" > ") + (w ? ` "${w}"` : "");
  };
  const add = (rule, el, detail) => {
    const d = describe(el);
    const key = `${rule}|${d}|${detail}`;
    if (seen.has(key)) return;
    seen.add(key);
    const r = el.getBoundingClientRect();
    out.push({ rule, el: d, box: [r.left, r.top, r.width, r.height].map(round), detail });
  };
  const ownText = (el) => [...el.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim() !== "");
  const padBox = (el) => {
    const r = el.getBoundingClientRect();
    const left = r.left + el.clientLeft;
    const top = r.top + el.clientTop;
    return { left, top, right: left + el.clientWidth, bottom: top + el.clientHeight };
  };
  const scrollsX = (el) => {
    for (let a = el.parentElement; a && a !== root; a = a.parentElement) {
      const s = css(a);
      if (/auto|scroll/.test(s.overflowX) && a.scrollWidth > a.clientWidth + 1) return true;
    }
    return false;
  };

  const all = [...document.body.querySelectorAll("*")].filter(
    (el) => !skip(el) && !(el instanceof SVGElement && el.tagName !== "svg"),
  );
  const els = all.filter(shown);

  // — clip, truncated: a text past its padding box —
  for (const el of els) {
    const texts = ownText(el);
    if (texts.length === 0 || el.matches("input, textarea, select, option")) continue;
    const s = css(el);
    if (s.display === "inline" || s.display === "contents") continue;
    const box = padBox(el);
    let right = -Infinity;
    let left = Infinity;
    let bottom = -Infinity;
    for (const n of texts) {
      const rg = document.createRange();
      rg.selectNodeContents(n);
      for (const q of rg.getClientRects()) {
        if (q.width < 1) continue;
        right = Math.max(right, q.right);
        left = Math.min(left, q.left);
        bottom = Math.max(bottom, q.bottom);
      }
    }
    if (right === -Infinity) continue;
    const over = Math.max(right - box.right, box.left - left);
    if (over > 1 && !/auto|scroll/.test(s.overflowX) && !scrollsX(el)) {
      const text = el.textContent.trim().replace(/\s+/g, " ");
      if (s.textOverflow === "ellipsis") {
        if (text.length <= 20) add("truncated", el, `"${text}" cut to an ellipsis (${round(over)} px short)`);
      } else
        add(
          "clip",
          el,
          s.overflowX === "visible" ? `spills ${round(over)} px out of its box` : `cut by ${round(over)} px`,
        );
    }
    const lineClamp = s.getPropertyValue("-webkit-line-clamp");
    if (bottom - box.bottom > 2 && /hidden|clip/.test(s.overflowY) && (lineClamp === "" || lineClamp === "none"))
      add("clip", el, `cut ${round(bottom - box.bottom)} px at its foot`);
  }

  // — scrollbar —
  /** How far a scroller's elements and its end padding reach along `axis` from its start, pseudo-elements aside (a
   *  hit band past the last control reaches no further). */
  const shownEnd = (el, axis) => {
    const b = padBox(el);
    const s = css(el);
    const all = document.createRange();
    all.selectNodeContents(el);
    let end = 0;
    for (const q of [
      all.getBoundingClientRect(),
      ...[...el.querySelectorAll("*")].map((c) => c.getBoundingClientRect()),
    ]) {
      if (q.width === 0 && q.height === 0) continue;
      end = Math.max(end, axis === "vertical" ? q.bottom - b.top + el.scrollTop : q.right - b.left + el.scrollLeft);
    }
    return end + px(axis === "vertical" ? s.paddingBottom : s.paddingRight);
  };
  for (const el of els) {
    const s = css(el);
    const bx = px(s.borderLeftWidth) + px(s.borderRightWidth);
    const by = px(s.borderTopWidth) + px(s.borderBottomWidth);
    for (const [axis, ov, extra, bar, room] of [
      [
        "vertical",
        s.overflowY,
        el.scrollHeight - el.clientHeight,
        el.offsetWidth - el.clientWidth - bx,
        el.clientHeight,
      ],
      [
        "horizontal",
        s.overflowX,
        el.scrollWidth - el.clientWidth,
        el.offsetHeight - el.clientHeight - by,
        el.clientWidth,
      ],
    ]) {
      if (!/auto|scroll/.test(ov)) continue;
      if (ov === "scroll" && extra <= 0 && bar > 0) add("scrollbar", el, `a ${axis} scrollbar with nothing to scroll`);
      // a field's text is no element of its own: what it scrolls is its own
      else if (extra > 0 && !el.matches("textarea, input, select") && shownEnd(el, axis) <= room + 0.5)
        add("scrollbar", el, `scrolls ${extra} px (${axis}) past all it shows: a hit band or a margin past its end`);
      else if (extra > 0 && extra <= 4) add("scrollbar", el, `scrolls ${extra} px (${axis}): its content nearly fits`);
    }
  }
  const page = document.scrollingElement ?? root;
  if (page.scrollWidth > page.clientWidth + 1)
    add("scrollbar", root, `the page scrolls sideways by ${page.scrollWidth - page.clientWidth} px`);

  // — edge —
  const FIELD = "input, select, textarea, svg, img, [role=switch], [role=checkbox], [role=radio], [role=slider]";
  const BOXED = "button, a[href], [role=button], [role=tab]";
  const showsBox = (el) => {
    const s = css(el);
    return (
      !/rgba\(0, 0, 0, 0\)|transparent/.test(s.backgroundColor) ||
      ["Top", "Right", "Bottom", "Left"].some(
        (k) => px(s[`border${k}Width`]) > 0 && !/rgba\(0, 0, 0, 0\)/.test(s[`border${k}Color`]),
      )
    );
  };
  const scrollsY = (el) => {
    for (let a = el.parentElement; a && a !== root; a = a.parentElement) {
      const s = css(a);
      if (/auto|scroll/.test(s.overflowY) && a.scrollHeight > a.clientHeight + 1) return true;
    }
    return false;
  };
  /** The boxes of `el`'s ancestors that hide their overflow across (not a scroller's: `scrollsX` says those). */
  const clipsX = (el) => {
    const out = [];
    for (let a = el.parentElement; a && a !== root; a = a.parentElement)
      if (/hidden|clip/.test(css(a).overflowX)) out.push(a.getBoundingClientRect());
    return out;
  };
  for (const el of els) {
    // the bars' handle, and a strip's tabs (they share the whole width of their sheet by design)
    if (el.closest("[data-bars-handle], [data-slot=tabs-list][data-variant=strip]")) continue;
    if (!(ownText(el).length > 0 || el.matches(FIELD) || (el.matches(BOXED) && showsBox(el)))) continue;
    const r = el.getBoundingClientRect();
    if (r.width >= W - 2) continue;
    // a text with no box of its own (a heading, a label) stands where its text can be, inside its padding and border: a
    // heading padded 12 px in from the window's edge is not against it
    const s = css(el);
    const inner = !el.matches(FIELD) && !el.matches(BOXED) && !showsBox(el);
    const pad = (k) => (inner ? px(s[`padding${k}`]) + px(s[`border${k}Width`]) : 0);
    const top = r.top + pad("Top");
    const bottom = r.bottom - pad("Bottom");
    // what of it is in sight across: a span past its line's ellipsis stands against nothing
    const sides = edgesOf({ left: r.left + pad("Left"), right: r.right - pad("Right") }, clipsX(el), W);
    if (sides === null) continue;
    const along = !scrollsY(el);
    if (along && top >= -0.5 && top < 1 && r.height < H - 2) sides.push("top");
    if (along && bottom > H - 1 && bottom <= H + 0.5 && r.height < H - 2) sides.push("bottom");
    if (sides.length === 0 || (scrollsX(el) && sides.every((k) => k.startsWith("left") || k.startsWith("right"))))
      continue;
    add("edge", el, `against the window's ${sides.join(" and ")} edge`);
  }

  // — ring: the kit's focus ring outside a control, cut by a clipping ancestor —
  const FOCUSABLE =
    "button, a[href], input:not([type=hidden]), select, textarea, [tabindex]:not([tabindex='-1']), [role=button], [role=tab], [role=menuitem], [role=switch], [role=checkbox], [role=radio], [role=slider], [role=option]";
  // the focus-visible rules that give an outline its style: Tailwind v4's `outline-2` draws only where
  // `--tw-outline-style` is not none, and `outline-none` at rest leaves it none unless such a rule sets it
  const styled = [];
  const inside = [];
  /** Each focus-visible rule's outline offset: its bare selector, its value, and its place in the cascade (its layer's
   *  rank, unlayered last; its specificity; its order), for the double rule. */
  const offsets = [];
  const layers = [];
  let order = 0;
  const specificity = (sel) => {
    const t = sel.replace(/\\./g, "x").replace(/:where\((?:[^()]|\([^()]*\))*\)/g, "");
    const ids = (t.match(/#[\w-]+/g) || []).length;
    const classes = (t.match(/\.[\w-]+|\[[^\]]*\]|:(?!not\(|is\(|has\(|where\()[\w-]+/g) || []).length;
    const types = (t.match(/(?:^|[\s>+~(,])[a-zA-Z][\w-]*/g) || []).length;
    return ids * 10000 + classes * 100 + types;
  };
  /** A selector without its focus-visible: a compound it leaves empty stands for any element (`[data-bar] *`). */
  const bare = (sel) => {
    const t = sel
      .replace(/(^|[\s>+~])\s*:focus-visible\b/g, "$1*")
      .replace(/(?<!\\):focus-visible\b/g, "")
      .trim();
    return t === "" ? "*" : t;
  };
  const IS_FV = /(?<!\\):focus-visible\b/;
  const listOf = (sel) => {
    const out = [];
    let depth = 0;
    let at = 0;
    for (let i = 0; i < sel.length; i++) {
      const ch = sel[i];
      if (ch === "\\") i++;
      else if (ch === "(" || ch === "[") depth++;
      else if (ch === ")" || ch === "]") depth--;
      else if (ch === "," && depth === 0) {
        out.push(sel.slice(at, i).trim());
        at = i + 1;
      }
    }
    out.push(sel.slice(at).trim());
    return out;
  };
  const visit = (rules, parents, live, layer = Infinity) => {
    for (const r of rules) {
      order++;
      if (r instanceof CSSMediaRule) {
        visit(r.cssRules, parents, live && matchMedia(r.conditionText || r.media.mediaText).matches, layer);
        continue;
      }
      if (typeof CSSLayerBlockRule !== "undefined" && r instanceof CSSLayerBlockRule) {
        if (!layers.includes(r.name)) layers.push(r.name);
        visit(r.cssRules, parents, live, layers.indexOf(r.name));
        continue;
      }
      if (r instanceof CSSStyleRule) {
        const sels = [];
        for (const sel of listOf(r.selectorText)) {
          if (parents.length === 0) sels.push(sel);
          else for (const q of parents) sels.push(sel.includes("&") ? sel.replace(/&/g, q) : `${q} ${sel}`);
        }
        // a style of its own (`outline-solid`'s), not Tailwind's `var(--tw-outline-style)` (what that is decides)
        const st = (
          r.style.getPropertyValue("outline-style") ||
          r.style.getPropertyValue("--tw-outline-style") ||
          r.style.getPropertyValue("outline")
        ).trim();
        if (live && st !== "" && !/^none\b/.test(st) && !/var\(/.test(st))
          for (const sel of sels) if (IS_FV.test(sel)) styled.push(bare(sel));
        // a ring a rule draws inside (a negative offset, a number or `var(--focus-offset-inset)` read at the root,
        // where the themes set it): nothing outside to cut
        const given = r.style.getPropertyValue("outline-offset").trim();
        const token = /^var\((--[\w-]+)\)$/.exec(given);
        const off = token ? css(root).getPropertyValue(token[1]).trim() : given;
        if (live && /^-/.test(off)) for (const sel of sels) if (IS_FV.test(sel)) inside.push(bare(sel));
        if (live && given !== "")
          for (const sel of sels)
            if (IS_FV.test(sel)) offsets.push({ sel: bare(sel), given, layer, spec: specificity(sel), order });
        if (r.cssRules && r.cssRules.length > 0) visit(r.cssRules, sels, live, layer);
        continue;
      }
      if (r.cssRules) visit(r.cssRules, parents, live, layer);
    }
  };
  for (const sheet of document.styleSheets) {
    try {
      visit(sheet.cssRules, [], true);
    } catch {
      // a sheet of another origin: none of the page's own
    }
  }
  /** Whether an outline ring would draw: its style not none at rest, or a focus-visible rule giving it one. */
  const outlineDraws = (el) =>
    css(el).getPropertyValue("--tw-outline-style").trim() !== "none" ||
    styled.some((sel) => {
      try {
        return el.matches(sel);
      } catch {
        return false;
      }
    });
  for (const el of els) {
    if (!el.matches(FOCUSABLE) || el.matches(":disabled, [aria-disabled=true]")) continue;
    const cls = el.getAttribute("class") || "";
    // a ring that never draws (outline style none): nothing to cut, but no focus shown at all
    if (/focus-visible:-?outline/.test(cls) && !/focus-visible:ring-/.test(cls) && !outlineDraws(el)) {
      add("ring", el, "its focus ring never draws (its outline's style none)");
      continue;
    }
    const ring = reach(cls, (name) => css(el).getPropertyValue(name).trim());
    if (ring === null) continue;
    if (
      inside.some((sel) => {
        try {
          return el.matches(sel);
        } catch {
          return false;
        }
      })
    )
      continue;
    if (ring === 0) continue;
    const r = el.getBoundingClientRect();
    for (let a = el.parentElement; a && a !== root && a !== document.body; a = a.parentElement) {
      const s = css(a);
      if (s.overflowX === "visible" && s.overflowY === "visible") continue;
      const b = padBox(a);
      // at rest inside it: one scrolled past its edge is no defect
      if (r.left < b.left - 0.5 || r.right > b.right + 0.5 || r.top < b.top - 0.5 || r.bottom > b.bottom + 0.5) break;
      // a scrolling area that keeps the focus ring in view (`@ngfxe/ui-kit/focus-room`): a control focused at its edge
      // is scrolled clear, its ring whole (web_app's ring-room row measures it)
      if (a.hasAttribute("data-focus-room")) break;
      const sides = [];
      if (s.overflowX !== "visible") {
        if (r.left - ring < b.left - 0.5) sides.push("start");
        if (r.right + ring > b.right + 0.5) sides.push("end");
      }
      if (s.overflowY !== "visible") {
        if (r.top - ring < b.top - 0.5) sides.push("top");
        if (r.bottom + ring > b.bottom + 0.5) sides.push("foot");
      }
      if (sides.length > 0) {
        add("ring", el, `its ${ring} px focus ring cut at its ${sides.join(", ")} by ${tag(a)}`);
        break;
      }
    }
  }

  // — double: a focus ring beside a control's own line, two lines where one should be —
  /** A colour's alpha, from its computed value. */
  const lineAlpha = (c) => {
    if (!c || c === "transparent") return 0;
    const slash = /\/\s*([\d.]+)(%?)\s*\)\s*$/.exec(c);
    if (slash) return parseFloat(slash[1]) / (slash[2] === "%" ? 100 : 1);
    const rgba = /^rgba\([^,]+,[^,]+,[^,]+,\s*([\d.]+)\)/.exec(c);
    return rgba ? parseFloat(rgba[1]) : 1;
  };
  /** A control's own line at rest, px: its widest visible border not its fill's colour, or an inset line. */
  const ownLine = (el) => {
    const s = css(el);
    let w = 0;
    for (const side of ["Top", "Right", "Bottom", "Left"]) {
      const bw = parseFloat(s[`border${side}Width`]) || 0;
      const col = s[`border${side}Color`];
      if (bw < 0.5 || /none|hidden/.test(s[`border${side}Style`]) || lineAlpha(col) < 0.1) continue;
      if (col === s.backgroundColor && lineAlpha(s.backgroundColor) > 0.9) continue;
      w = Math.max(w, bw);
    }
    for (const layer of listOf(s.boxShadow || "none")) {
      const m = /^(.*?)\s*0px 0px 0px ([\d.]+)px inset$/.exec(layer);
      if (m && lineAlpha(m[1]) >= 0.1) w = Math.max(w, parseFloat(m[2]));
    }
    return w;
  };
  /** The outline offset a control's focus-visible rules give it, px: the winning rule's, by layer, specificity and
   *  order; null where none sets one. */
  const ringOffset = (el) => {
    let win = null;
    for (const o of offsets) {
      let ok;
      try {
        ok = el.matches(o.sel);
      } catch {
        ok = false;
      }
      if (!ok) continue;
      if (
        win === null ||
        o.layer > win.layer ||
        (o.layer === win.layer && (o.spec > win.spec || (o.spec === win.spec && o.order > win.order)))
      )
        win = o;
    }
    if (win === null) return null;
    const token = /^var\((--[\w-]+)\)$/.exec(win.given);
    const v = parseFloat(token ? css(el).getPropertyValue(token[1]) : win.given);
    return Number.isFinite(v) ? v : null;
  };
  for (const el of els) {
    if (!el.matches(FOCUSABLE) || el.matches(":disabled, [aria-disabled=true]") || !outlineDraws(el)) continue;
    const line = ownLine(el);
    if (line < 0.5) continue;
    const offset = ringOffset(el);
    if (offset === null || !beside(offset, line, window.devicePixelRatio || 1)) continue;
    add("double", el, `its focus ring ${round(offset)} px off its own ${round(line)} px line: two lines`);
  }

  // — heights: controls side by side in a row —
  const CONTROL =
    "button, [role=button], input:not([type=checkbox]):not([type=radio]):not([type=hidden]):not([type=range]), select, [role=combobox], [role=tab], a[data-slot=button]";
  const controlOf = (c) =>
    c.matches(CONTROL)
      ? c
      : c.children.length === 1 && c.firstElementChild.matches(CONTROL)
        ? c.firstElementChild
        : null;
  const rowsDone = new Set();
  /** A gallery's section: its rows show a component's variants side by side by design. */
  const GALLERY = "[data-gallery-section]";
  for (const el of els) {
    if (!el.matches(CONTROL) || el.closest(GALLERY)) continue;
    const parent = el.parentElement?.matches(CONTROL) ? null : el.parentElement;
    const holder = parent && [...parent.children].includes(el) ? parent : null;
    for (const p of [holder, holder?.parentElement]) {
      if (!p || rowsDone.has(p)) continue;
      rowsDone.add(p);
      const peers = [...p.children]
        .map(controlOf)
        .filter((c) => c !== null && shown(c) && !skip(c) && showsBox(c))
        .map((c) => ({ c, r: c.getBoundingClientRect() }));
      if (peers.length < 2) continue;
      const rows = [];
      for (const q of peers) {
        const row = rows.find(
          (g) =>
            Math.min(g[0].r.bottom, q.r.bottom) - Math.max(g[0].r.top, q.r.top) >
            Math.min(g[0].r.height, q.r.height) / 2,
        );
        if (row) row.push(q);
        else rows.push([q]);
      }
      for (const row of rows) {
        if (row.length < 2) continue;
        const hs = row.map((q) => round(q.r.height));
        if (Math.max(...hs) - Math.min(...hs) > 1)
          add("heights", p, `controls of ${[...new Set(hs)].join(", ")} px side by side`);
      }
    }
  }

  // — icon —
  for (const svg of els.filter((e) => e.matches("svg.lucide"))) {
    const s = css(svg);
    const sizes = ["icon", "icon-sm", "icon-xs"]
      .map((t) => px(s.getPropertyValue(`--spacing-${t}`)))
      .filter((v) => v > 0);
    const w = svg.getBoundingClientRect().width;
    if (sizes.length > 0 && !sizes.some((v) => Math.abs(v - w) < 0.6))
      add("icon", svg, `${round(w)} px; the icons' sizes ${sizes.map(round).join(", ")}`);
  }

  // — spacing: a gap or a margin off the scale —
  const SPACE_TOKENS = [
    "gap",
    "gap-lg",
    "pad",
    "row-x",
    "row-y",
    "page-gap",
    "section-gap",
    "grid-gap",
    "card-gap",
    "page-pad",
    "chrome-inset",
  ];
  const onScale = (v, s) => {
    const a = Math.abs(v);
    if (a < 0.5) return true;
    const n = Math.round(a);
    if (Math.abs(a - n) < 0.05 && (n === 1 || (n <= 16 && n % 2 === 0) || n % 4 === 0)) return true;
    return SPACE_TOKENS.some((t) => Math.abs(px(s.getPropertyValue(`--spacing-${t}`)) - a) < 0.6);
  };
  const autoSides = (el) => {
    const cls = el.getAttribute("class") || "";
    const sides = new Set();
    for (const m of cls.matchAll(/(?:^|\s)(?:[^\s:]+:)*-?m([trblxyse]?)-auto(?=\s|$)/g)) {
      const k = m[1];
      if (k === "" || k === "x" || k === "l" || k === "s") sides.add("left");
      if (k === "" || k === "x" || k === "r" || k === "e") sides.add("right");
      if (k === "" || k === "y" || k === "t") sides.add("top");
      if (k === "" || k === "y" || k === "b") sides.add("bottom");
    }
    return sides;
  };
  for (const el of els) {
    if (el.matches(LIBRARY)) continue;
    const s = css(el);
    if (/flex|grid/.test(s.display)) {
      for (const [name, v] of [
        ["gap", px(s.columnGap)],
        ["row gap", px(s.rowGap)],
      ])
        if (v > 0 && !onScale(v, s)) add("spacing", el, `${name} ${round(v)} px off the scale`);
    }
    // a margin as laid out: an auto margin centring a box (both sides alike, or a large one) is not on the scale
    const [mt, mr, mb, ml] = [s.marginTop, s.marginRight, s.marginBottom, s.marginLeft].map(px);
    const centred = Math.abs(ml - mr) < 0.5 && ml > 16;
    // a control taller than its line, pulled in by equal margins that keep the line's height (the kit's flush button,
    // an ⓘ, a chevron)
    const ps = el.parentElement ? css(el.parentElement) : null;
    const line = ps ? (ps.lineHeight === "normal" ? parseFloat(ps.fontSize) * 1.2 : px(ps.lineHeight)) : 0;
    const keepsLine =
      mt < 0 && Math.abs(mt - mb) < 0.5 && Math.abs(el.getBoundingClientRect().height + 2 * mt - line) < 0.6;
    const auto = autoSides(el);
    for (const [side, v] of [
      ["top", mt],
      ["right", mr],
      ["bottom", mb],
      ["left", ml],
    ]) {
      if (auto.has(side) || ((side === "left" || side === "right") && (centred || Math.abs(v) > 96))) continue;
      if ((side === "top" || side === "bottom") && keepsLine) continue;
      if (v !== 0 && !onScale(v, s)) add("spacing", el, `margin-${side} ${round(v)} px off the scale`);
    }
  }

  // — align: peers in a row whose text stands apart, peers in a column whose start edges do —
  for (const el of els) {
    if (el.closest(GALLERY)) continue;
    const s = css(el);
    if (!/flex/.test(s.display) || s.flexDirection.startsWith("column")) continue;
    const lines = [];
    for (const c of el.children) {
      if (!shown(c) || skip(c)) continue;
      const holder =
        ownText(c).length > 0
          ? c
          : c.children.length === 1 && ownText(c.firstElementChild).length > 0
            ? c.firstElementChild
            : null;
      if (!holder) continue;
      const rg = document.createRange();
      rg.selectNodeContents(ownText(holder)[0]);
      const q = [...rg.getClientRects()].find((x) => x.width >= 1);
      if (!q) continue;
      const hs = css(holder);
      lines.push({ c, mid: (q.top + q.bottom) / 2, font: `${hs.fontSize}/${hs.lineHeight}/${hs.fontFamily}` });
    }
    for (let i = 1; i < lines.length; i++) {
      const a = lines[i - 1];
      const b = lines[i];
      const d = Math.abs(a.mid - b.mid);
      if (a.font === b.font && d >= 1 && d <= 4) add("align", el, `text of side-by-side peers ${round(d)} px apart`);
    }
  }
  for (const el of els) {
    if (el.closest(GALLERY)) continue;
    const s = css(el);
    if (/flex/.test(s.display) && !s.flexDirection.startsWith("column")) continue;
    if (/grid|inline/.test(s.display)) continue;
    const kinds = new Map();
    for (const c of el.children) {
      if (!shown(c) || skip(c) || /absolute|fixed/.test(css(c).position)) continue;
      const k = tag(c);
      if (!kinds.has(k)) kinds.set(k, []);
      kinds.get(k).push(c.getBoundingClientRect().left);
    }
    for (const [k, xs] of kinds) {
      if (xs.length < 3) continue;
      const d = Math.max(...xs) - Math.min(...xs);
      if (d >= 0.75 && d <= 4) add("align", el, `the start edges of its ${xs.length} ${k} ${round(d)} px apart`);
    }
  }

  // — inset —
  const BOXES =
    "[data-slot=card], [data-slot=dialog-content], [data-slot=alert-dialog-content], [data-slot=sheet-content], [data-slot=drawer], [data-slot=dropdown-menu-content], [data-slot=menubar-content], [data-slot=menu-sheet], [data-slot=list-row], [data-slot=action-row], [data-slot=panel-header], [data-slot=tooltip-content], [data-slot=callout]";
  for (const el of els.filter((e) => e.matches(BOXES) && !e.matches(LIBRARY))) {
    const s = css(el);
    const [pl, pr, pt, pb] = [s.paddingLeft, s.paddingRight, s.paddingTop, s.paddingBottom].map(px);
    if (Math.abs(pl - pr) > 1) add("inset", el, `padding ${round(pl)} px at its start, ${round(pr)} px at its end`);
    if (
      el.matches(
        "[data-slot=card], [data-slot=list-row], [data-slot=action-row], [data-slot$=menu-content], [data-slot=menubar-content], [data-slot=tooltip-content], [data-slot=callout]",
      ) &&
      Math.abs(pt - pb) > 1
    )
      add("inset", el, `padding ${round(pt)} px at its top, ${round(pb)} px at its foot`);
  }

  // — states: the page's hover and pressed rules (in force where their media is), each selector without its state —
  const hover = [];
  const press = [];
  const focus = [];
  const parts = (sel) => {
    const list = [];
    let depth = 0;
    let at = 0;
    for (let i = 0; i < sel.length; i++) {
      const ch = sel[i];
      if (ch === "(" || ch === "[") depth++;
      else if (ch === ")" || ch === "]") depth--;
      else if (ch === "," && depth === 0) {
        list.push(sel.slice(at, i).trim());
        at = i + 1;
      }
    }
    list.push(sel.slice(at).trim());
    return list;
  };
  const strip = (sel, re) => {
    // the state removed, a list it left empty or with an empty item tidied (`:where([data-pressed], :active)`)
    const t = sel
      .replace(re, "")
      .replace(/\(\s*,\s*/g, "(")
      .replace(/\s*,\s*\)/g, ")")
      .replace(/:(?:where|is)\(\s*\)/g, "")
      .trim();
    return t === "" || /[\s>+~]$/.test(t) ? `${t}*` : t;
  };
  /** A selector up to the compound its state is on: what the state belongs to, itself or its parts (`group-hover:`
   *  changes a group's parts: `.group:hover .part` is the group's hover). */
  const upTo = (sel, re) => {
    re.lastIndex = 0;
    const m = re.exec(sel);
    re.lastIndex = 0;
    if (!m) return sel;
    let depth = 0;
    for (let i = 0; i < sel.length; i++) {
      const ch = sel[i];
      if (ch === "\\") {
        i++;
        continue;
      }
      if (ch === "(" || ch === "[") depth++;
      else if (ch === ")" || ch === "]") depth--;
      else if (i > m.index && depth === 0 && /[\s>+~]/.test(ch)) return sel.slice(0, i);
    }
    return sel;
  };
  // a state in a selector, not in an escaped class name (`.not-disabled\:hover\:bg-hover`'s own)
  const HOVER = /(?<!\\):hover\b|(?<!\\)\[data-highlighted\]/g;
  const FOCUS = /(?<!\\):focus(?![-\w])/g;
  const PRESS = /(?<!\\):active\b|(?<!\\)\[data-pressed\]/g;
  const walk = (rules, parents, live) => {
    for (const r of rules) {
      if (r instanceof CSSMediaRule) {
        walk(r.cssRules, parents, live && matchMedia(r.conditionText || r.media.mediaText).matches);
        continue;
      }
      if (r instanceof CSSStyleRule) {
        const sels = [];
        for (const sel of parts(r.selectorText)) {
          if (parents.length === 0) sels.push(sel);
          else for (const p of parents) sels.push(sel.includes("&") ? sel.replace(/&/g, p) : `${p} ${sel}`);
        }
        if (live)
          for (const sel of sels) {
            // Tailwind's group state on a part: `.part:is(:where(.group):hover *)` is the group's own
            for (const m of sel.matchAll(/:where\(([^()]+)\)(?::hover|\[data-highlighted\])/g)) hover.push(m[1]);
            for (const m of sel.matchAll(/:where\(([^()]+)\)(?::active|\[data-pressed\])/g)) press.push(m[1]);
            // a state a row draws for a button in it (`.row:has([data-open]:hover)`) is the button's own
            for (const m of sel.matchAll(/(?<!\\):has\(((?:[^()]|\([^()]*\))*)\)/g)) {
              if (HOVER.test(m[1])) hover.push(strip(m[1], HOVER));
              HOVER.lastIndex = 0;
              if (PRESS.test(m[1])) press.push(strip(m[1], PRESS));
              PRESS.lastIndex = 0;
            }
            if (HOVER.test(sel)) hover.push(strip(upTo(sel, HOVER), HOVER));
            HOVER.lastIndex = 0;
            if (PRESS.test(sel)) press.push(strip(upTo(sel, PRESS), PRESS));
            PRESS.lastIndex = 0;
            if (FOCUS.test(sel)) focus.push(strip(upTo(sel, FOCUS), FOCUS));
            FOCUS.lastIndex = 0;
          }
        if (r.cssRules && r.cssRules.length > 0) walk(r.cssRules, sels, live);
        continue;
      }
      if (r.cssRules) walk(r.cssRules, parents, live);
    }
  };
  for (const sheet of document.styleSheets) {
    try {
      walk(sheet.cssRules, [], true);
    } catch {
      // a sheet of another origin: none of the page's own
    }
  }
  const matchesAny = (el, sels) =>
    sels.some((sel) => {
      try {
        return el.matches(sel);
      } catch {
        return false;
      }
    });
  const hovers = matchMedia("(hover: hover)").matches;
  /** A menu item: highlighted with the focus, which follows the pointer; it acts and the menu closes. */
  const MENU_ITEM =
    "[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=option], [data-slot$=menu-item]";
  /** A toggle: what it shows changes as it is pressed, so it needs no pressed look. */
  const TOGGLE =
    "[role=switch], [role=checkbox], [role=radio], [role=tab], [role=menuitemradio], [role=menuitemcheckbox], [data-slot=switch], [data-slot=checkbox], [data-slot=radio-group-item], [data-slot=segmented-item], [data-slot=radio-card], [aria-expanded], [aria-pressed]";
  const INTERACTIVE =
    "button, a[data-slot], [role=button], [role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=tab], [role=option], [data-slot=radio-card], [data-slot=segmented-item], summary";
  for (const el of els) {
    if (!el.matches(INTERACTIVE) || el.matches(":disabled, [aria-disabled=true], [data-disabled]")) continue;
    const missing = [];
    const item = el.matches(MENU_ITEM);
    if (hovers && !matchesAny(el, hover) && !(item && matchesAny(el, focus))) missing.push("hover");
    if (!item && !el.matches(TOGGLE) && !matchesAny(el, press)) missing.push("pressed");
    if (missing.length > 0) add("states", el, `no ${missing.join(" or ")} state`);
  }

  // — z: an overlay under something of the page —
  const OVERLAY =
    "[role=menu], [role=listbox], [role=dialog], [role=alertdialog], [role=tooltip], [data-sonner-toast], [data-slot$=-content][data-open], [data-slot$=-content][data-state=open]";
  for (const el of els.filter((e) => e.matches(OVERLAY))) {
    const r = el.getBoundingClientRect();
    const pts = [
      [r.left + r.width / 2, r.top + r.height / 2],
      [r.left + 6, r.top + 6],
      [r.right - 6, r.top + 6],
      [r.left + 6, r.bottom - 6],
      [r.right - 6, r.bottom - 6],
    ].filter(([x, y]) => x >= 0 && y >= 0 && x < W && y < H);
    for (const [x, y] of pts) {
      const hit = document.elementFromPoint(x, y);
      if (!hit || el.contains(hit) || hit.closest(OVERLAY) || hit.closest("[data-slot$=-overlay]")) continue;
      add("z", el, `under ${tag(hit)} at (${round(x)}, ${round(y)})`);
      break;
    }
  }
  // — surface: what a box shows (its own colour, else what shows through it), and each side's meeting —
  const CLEAR = /rgba\(0, 0, 0, 0\)|transparent/;
  const paint = (el) => {
    for (let e = el; e; e = e.parentElement) {
      const s = css(e);
      if (s.backgroundImage !== "none") return `an image (${tag(e)})`;
      if (!CLEAR.test(s.backgroundColor)) return s.backgroundColor;
    }
    return "the page";
  };
  const SURFACE =
    "aside, header, footer, nav, [data-menu], [data-slot^=app-frame-], [data-slot=panel-header], [data-slot=slide-panel], [data-slot=card], [data-slot=sheet-content], [data-slot=drawer], [data-slot=dialog-content], [data-slot=alert-dialog-content], [data-slot=dropdown-menu-content], [data-slot=menubar-content], [data-slot=popover-content], [data-slot=tooltip-content], [data-slot=callout]";
  const thinLines = (el) =>
    ["::before", "::after"]
      .map((k) => getComputedStyle(el, k))
      .filter(
        (q) =>
          q.content !== "none" &&
          q.position === "absolute" &&
          (px(q.width) <= 2 || px(q.height) <= 2) &&
          (!CLEAR.test(q.backgroundColor) ||
            ["Top", "Right", "Bottom", "Left"].some((k) => px(q[`border${k}Width`]) > 0)),
      );
  const SIDES = [
    ["start", "Left", (r, t) => [r.left - 2, r.top + r.height * t]],
    ["end", "Right", (r, t) => [r.right + 2, r.top + r.height * t]],
    ["top", "Top", (r, t) => [r.left + r.width * t, r.top - 2]],
    ["foot", "Bottom", (r, t) => [r.left + r.width * t, r.bottom + 2]],
  ];
  const FACING = { Left: "Right", Right: "Left", Top: "Bottom", Bottom: "Top" };
  for (const el of els.filter((e) => e.matches(SURFACE))) {
    const s = css(el);
    if (CLEAR.test(s.backgroundColor) && s.backgroundImage === "none") continue;
    const r = el.getBoundingClientRect();
    if (r.width < 32 || r.height < 24) continue;
    // covered by an overlay (a sheet docked over the phone's bar, a dialog over a panel): it meets the overlay
    const mid = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    if (mid && !el.contains(mid) && !mid.contains(el) && mid.closest(OVERLAY + ", [data-slot$=-overlay]")) continue;
    const own = paint(el);
    const shadow = s.boxShadow !== "none";
    const lines = thinLines(el);
    /** Its edge on side `k` drawn by what holds it (a wrapper's border there) or by a child at its edge. */
    const edgeBeside = (k) => {
      const mine = { Left: r.left, Right: r.right, Top: r.top, Bottom: r.bottom }[k];
      const near = (e) => {
        const q = css(e);
        const b = e.getBoundingClientRect();
        const at = { Left: b.left, Right: b.right, Top: b.top, Bottom: b.bottom }[k];
        return px(q[`border${k}Width`]) > 0 && !CLEAR.test(q[`border${k}Color`]) && Math.abs(at - mine) <= 2;
      };
      for (let a = el.parentElement, n = 0; a && n < 3; a = a.parentElement, n++) if (near(a)) return true;
      return [...el.children].some(near);
    };
    for (const [side, k, at] of SIDES) {
      if (px(s[`border${k}Width`]) > 0 && !CLEAR.test(s[`border${k}Color`])) continue;
      if (shadow || lines.some((q) => q[k.toLowerCase()] === "0px" || px(q[k.toLowerCase()]) <= 0.5)) continue;
      if (edgeBeside(k)) continue;
      let meets = 0;
      let drawn = false;
      let other = "";
      for (const t of [0.25, 0.5, 0.75]) {
        const [x, y] = at(r, t);
        if (x < 0 || y < 0 || x >= W || y >= H) continue;
        const hit = document.elementFromPoint(x, y);
        if (!hit || el.contains(hit) || hit.contains(el)) continue;
        const theirs = paint(hit);
        // the same surface, or a scrim dimming what is under an overlay (a translucent fill, no surface of its own)
        if (theirs === own || /^rgba\(.*,\s*0?\.\d+\)$|\/\s*0?\.\d+\)$/.test(theirs)) continue;
        meets++;
        other = theirs;
        // its neighbour's own border facing it, at its edge
        for (let e = hit; e && !e.contains(el); e = e.parentElement) {
          const q = css(e);
          const f = FACING[k];
          const b = e.getBoundingClientRect();
          const edge = { Left: b.left, Right: b.right, Top: b.top, Bottom: b.bottom }[f];
          const mine = { Left: r.left, Right: r.right, Top: r.top, Bottom: r.bottom }[k];
          if (px(q[`border${f}Width`]) > 0 && !CLEAR.test(q[`border${f}Color`]) && Math.abs(edge - mine) <= 2)
            drawn = true;
          if (!CLEAR.test(q.backgroundColor) || q.backgroundImage !== "none") break;
        }
      }
      if (meets >= 2 && !drawn) add("surface", el, `its ${side} meets ${other} (it is ${own}) with no edge drawn`);
    }
  }

  // — colours: a 1 × 1 canvas paints a stack of fills as the page does, in any computed colour syntax (oklch, oklab,
  // color(srgb …)), and reads the pixel back —
  const ink = document.createElement("canvas");
  ink.width = 1;
  ink.height = 1;
  const pen = ink.getContext("2d", { willReadFrequently: true });
  const NONE = "rgb(0 0 0 / 0)";
  /** How opaque a colour is, 0 to 1. */
  const alphaOf = (c) => {
    pen.clearRect(0, 0, 1, 1);
    pen.globalAlpha = 1;
    pen.fillStyle = NONE;
    pen.fillStyle = c;
    pen.fillRect(0, 0, 1, 1);
    return pen.getImageData(0, 0, 1, 1).data[3] / 255;
  };
  /** The opaque colour `layers` paint over white, bottom first, each `[colour, opacity]`. */
  const painted = (layers) => {
    pen.globalAlpha = 1;
    pen.fillStyle = "#fff";
    pen.fillRect(0, 0, 1, 1);
    for (const [c, a] of layers) {
      pen.globalAlpha = a;
      pen.fillStyle = NONE;
      pen.fillStyle = c;
      pen.fillRect(0, 0, 1, 1);
    }
    const d = pen.getImageData(0, 0, 1, 1).data;
    return [d[0], d[1], d[2]];
  };
  /** An element's opacity times its ancestors'. */
  const fade = (el) => {
    let o = 1;
    for (let e = el; e; e = e.parentElement) o *= Number(css(e).opacity);
    return o;
  };
  /** The fills under point (`x`, `y`) of `el`, its own first, bottom first; null over a picture, a gradient or a
   *  canvas. A floating box (absolute, fixed) shows what lies under it there, not what holds it. */
  const groundOf = (el, x, y) => {
    const layers = [];
    const seen = new Set();
    for (let e = el; e && !seen.has(e);) {
      seen.add(e);
      const s = css(e);
      if (s.backgroundImage !== "none" || e.matches("img, canvas, video, iframe")) return null;
      const a = alphaOf(s.backgroundColor);
      const o = fade(e);
      if (a > 0) layers.push([s.backgroundColor, o]);
      if (a >= 0.999 && o >= 0.999) break;
      if (/absolute|fixed/.test(s.position)) {
        const stack = document.elementsFromPoint(x, y);
        const at = stack.findIndex((u) => e.contains(u));
        const under = stack.slice(at + 1).find((u) => !e.contains(u) && !u.contains(e));
        if (under) {
          e = under;
          continue;
        }
      }
      e = e.parentElement;
    }
    return layers.reverse();
  };
  const OFF = ":disabled, [aria-disabled='true'], [data-disabled]";
  /** Part of a control that cannot act (WCAG sets its text no contrast), or the label of one. */
  const inactive = (el) => {
    if (el.closest(OFF) !== null) return true;
    const c = el.closest("label")?.control ?? null;
    return c !== null && c.matches(OFF);
  };

  // — contrast: each text against the ground under it (a field's value, or its placeholder) —
  const TYPED = "input:not([type=checkbox]):not([type=radio]):not([type=range]):not([type=color]), textarea";
  for (const el of els) {
    const texts = ownText(el);
    const typed = el.matches(TYPED);
    if ((texts.length === 0 && !typed) || inactive(el)) continue;
    const s = css(el);
    let colour = s.color;
    let at;
    if (typed) {
      if (el.value === "" && el.placeholder === "") continue;
      if (el.value === "") colour = getComputedStyle(el, "::placeholder").color;
      const r = el.getBoundingClientRect();
      at = { x: r.left + px(s.borderLeftWidth) + px(s.paddingLeft) + 1, y: r.top + r.height / 2 };
    } else {
      const rg = document.createRange();
      rg.selectNodeContents(texts[0]);
      const q = [...rg.getClientRects()].find((x) => x.width >= 1);
      if (!q) continue;
      at = { x: q.left + q.width / 2, y: q.top + q.height / 2 };
    }
    if (at.x < 0 || at.y < 0 || at.x >= W || at.y >= H || alphaOf(colour) === 0) continue;
    const ground = groundOf(el, at.x, at.y);
    if (ground === null) continue;
    const fs = parseFloat(s.fontSize);
    const large = fs >= 24 || (fs >= 18.66 && Number(s.fontWeight) >= 700);
    const need = large ? 3 : 4.5;
    const got = ratio(painted([...ground, [colour, fade(el)]]), painted(ground));
    // 0.02: the canvas's 8-bit channels
    if (got < need - 0.02) add("contrast", el, `${got.toFixed(2)}:1 against its ground (${need}:1 wanted)`);
  }

  // — boundary: a field's edge (else its fill), a checked or selected state's edge, against its ground; a segment is
  // told by its words, a radio card by its radio (its edge and its state), the palette's search by its place, its
  // words and its icon (its line a divider's) —
  const FIELDS =
    "input:not([type=hidden]):not([type=range]):not([type=file]):not([type=color]), select, textarea, [role=checkbox], [role=radio]:not([data-slot=segmented-item]), [role=switch], [role=combobox]:not([cmdk-input])";
  const CUES = "[aria-selected='true'], [aria-checked='true'], [data-state='checked']";
  const SIDE_KEYS = ["Top", "Right", "Bottom", "Left"];
  for (const card of els) {
    const field = card.matches(FIELDS);
    if ((!field && !card.matches(CUES)) || card.closest(OFF)) continue;
    const el = card.matches("[data-slot=radio-card]")
      ? (card.querySelector("[data-slot=radio-card-dot]") ?? card)
      : card;
    if (el.parentElement === null) continue;
    const s = css(el);
    // a native check or radio draws its own box
    if (el.matches("input[type=checkbox], input[type=radio]") && s.appearance !== "none") continue;
    const r = el.getBoundingClientRect();
    if (r.width < 6 || r.height < 6) continue;
    const edges = SIDE_KEYS.filter((k) => px(s[`border${k}Width`]) >= 0.5 && alphaOf(s[`border${k}Color`]) > 0);
    // a state shown by no edge (a segment's thumb, a tab's mark) has no boundary
    if (!field && edges.length === 0) continue;
    const ground = groundOf(el.parentElement, Math.max(0, r.left - 1), r.top + r.height / 2);
    if (ground === null) continue;
    const g = painted(ground);
    const o = fade(el);
    const edge = Math.max(0, ...edges.map((k) => ratio(painted([...ground, [s[`border${k}Color`], o]]), g)));
    const fill = alphaOf(s.backgroundColor) > 0 ? ratio(painted([...ground, [s.backgroundColor, o]]), g) : 1;
    if (Math.max(edge, fill) < 3 - 0.02)
      add(
        "boundary",
        el,
        `${edges.length > 0 ? `its edge ${edge.toFixed(2)}:1` : "no edge"}, its fill ${fill.toFixed(2)}:1 against its ground (3:1 wanted)`,
      );
  }

  // — target: under a finger, 44 × 44 px with the hit band; a check's or a radio's row label is its target —
  if (matchMedia("(any-pointer: coarse)").matches) {
    const TARGETS =
      "button, a[href], [role=button], [role=tab], [role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=option], [cmdk-item], [role=switch], [role=checkbox], [role=radio], [role=treeitem], input:not([type=hidden]), select, textarea, summary";
    /** The box a press reaches: the element's own and its positioned pseudo-elements' (a hit band). */
    const hitOf = (el) => {
      const r = el.getBoundingClientRect();
      const box = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
      // an unplaced element's band is laid out in the nearest placed one (a row's opener, whose reach is the whole row)
      const placed = css(el).position === "static" ? el.offsetParent : el;
      if (placed === null || (placed !== el && css(placed).position === "static")) return box;
      const p = padBox(placed);
      for (const k of ["::before", "::after"]) {
        const q = getComputedStyle(el, k);
        if (q.content === "none" || q.position !== "absolute") continue;
        const w = px(q.width) + px(q.paddingLeft) + px(q.paddingRight) + px(q.borderLeftWidth) + px(q.borderRightWidth);
        const h =
          px(q.height) + px(q.paddingTop) + px(q.paddingBottom) + px(q.borderTopWidth) + px(q.borderBottomWidth);
        const left = q.left !== "auto" ? p.left + px(q.left) : p.right - px(q.right) - w;
        const top = q.top !== "auto" ? p.top + px(q.top) : p.bottom - px(q.bottom) - h;
        box.left = Math.min(box.left, left);
        box.top = Math.min(box.top, top);
        box.right = Math.max(box.right, left + w);
        box.bottom = Math.max(box.bottom, top + h);
      }
      return box;
    };
    for (const el of els) {
      // a board in the compact density shows a pointer's controls by design (the gallery's)
      if (!el.matches(TARGETS) || el.closest("[data-density='compact']")) continue;
      const box = hitOf(el);
      const label = el.closest("label") ?? (el.id ? document.querySelector(`label[for="${CSS.escape(el.id)}"]`) : null);
      if (label !== null && shown(label)) {
        const q = label.getBoundingClientRect();
        box.left = Math.min(box.left, q.left);
        box.top = Math.min(box.top, q.top);
        box.right = Math.max(box.right, q.right);
        box.bottom = Math.max(box.bottom, q.bottom);
      }
      const w = box.right - box.left;
      const h = box.bottom - box.top;
      if (w < 43.5 || h < 43.5) add("target", el, `${round(w)} × ${round(h)} px with its hit band (44 × 44 wanted)`);
    }
  }

  // — form-row: a settings row's label in line with its control —
  /** A text node's first line (`last`: its last), as its line height lays it: middle, top and bottom. */
  const lineOf = (node, last = false) => {
    const rg = document.createRange();
    rg.selectNodeContents(node);
    const qs = [...rg.getClientRects()].filter((x) => x.width >= 1);
    const q = last ? qs.at(-1) : qs[0];
    if (!q) return null;
    const s = css(node.parentElement);
    const lh = s.lineHeight === "normal" ? parseFloat(s.fontSize) * 1.2 : px(s.lineHeight);
    const mid = (q.top + q.bottom) / 2;
    return { mid, top: mid - lh / 2, bottom: mid + lh / 2 };
  };
  /** The text nodes under `root` that draw, outside `out`. */
  const textsIn = (root, out) => {
    const found = [];
    const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode())
      if (n.textContent.trim() !== "" && !n.parentElement.closest(out) && lineOf(n) !== null) found.push(n);
    return found;
  };
  /** A control that centres its text: its first line is its box's middle. A radio card is led by its words (its first
   *  line at the field's lead): its box is its edge. */
  const CENTRED =
    "input:not([type=checkbox]):not([type=radio]):not([type=hidden]), select, textarea, button:not([data-slot=radio-card]), [role=combobox], [data-slot=segmented]";
  /** Never a control's first line: a check's box, a radio's, a switch, and what assistive technology reads. */
  const GLYPHS =
    "[role=checkbox], [role=radio]:not([data-slot=radio-card]), [role=switch], input[type=checkbox], input[type=radio], [aria-hidden='true'], .sr-only, [hidden]";
  /** A check's or radio's box: where one leads a control's words, it stands on their first line. */
  const BOXES_OF_CHOICE =
    "[role=checkbox], [role=radio]:not([data-slot=radio-card]), input[type=checkbox], input[type=radio]";
  /** A label cell's words, not its toggle's nor its mark's. */
  const ASIDE = "button, [data-option-kind], [data-kind], [data-slot=caption], [data-slot=badge], " + GLYPHS;
  for (const row of els.filter((e) => e.matches("[data-slot=form-row], [data-config-row]"))) {
    const kids = [...row.children].filter(shown);
    const labelCell = row.querySelector(":scope > [data-slot=form-row-label]") ?? kids[0];
    const controlCell = row.querySelector(":scope > [data-slot=form-row-control]") ?? kids[1];
    if (!labelCell || !controlCell) continue;
    const words = textsIn(labelCell.querySelector("label") ?? labelCell, ASIDE);
    if (words.length === 0) continue;
    // the control's lead: a box it draws is its edge; its first line a centring control's middle, else its first
    // words'; a check's or radio's box before its words stands on their first line
    let edge = null;
    let mid = null;
    let glyph = null;
    const walk = document.createTreeWalker(controlCell, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
      acceptNode: (n) =>
        n.nodeType === 1 && n.matches(GLYPHS)
          ? NodeFilter.FILTER_REJECT
          : n.nodeType === 3 && (n.textContent.trim() === "" || n.parentElement.closest(GLYPHS))
            ? NodeFilter.FILTER_SKIP
            : NodeFilter.FILTER_ACCEPT,
    });
    for (let n = walk.currentNode; n && mid === null; n = walk.nextNode()) {
      if (n.nodeType === 3) {
        const l = lineOf(n);
        if (l === null) continue;
        mid = l.mid;
        edge ??= l.top;
        continue;
      }
      // the walk skips a check's box: the first one ahead of the words, among the children holding them
      glyph ??= [...n.children].find((k) => k.matches(BOXES_OF_CHOICE) && shown(k)) ?? null;
      const r = n.getBoundingClientRect();
      if (n === controlCell || r.width < 1 || r.height < 1) continue;
      if (n.matches(CENTRED)) {
        mid = r.top + r.height / 2;
        edge ??= r.top;
      } else if (showsBox(n)) edge ??= r.top;
    }
    if (mid === null) continue;
    // a line of words beside a control (a card's size and its Change…): the line's edge the tallest of it, the box a
    // control on that line draws
    for (const c of controlCell.querySelectorAll(CENTRED)) {
      if (!shown(c) || c.closest(GLYPHS)) continue;
      const r = c.getBoundingClientRect();
      if (r.width >= 1 && r.top <= mid && r.bottom >= mid) edge = Math.min(edge, r.top);
    }
    const lc = labelCell.getBoundingClientRect();
    const cc = controlCell.getBoundingClientRect();
    const columns = cc.left >= lc.right - 1 && cc.top < lc.bottom;
    const stacked = !columns && cc.top >= lc.top + 1;
    // the label's line holds its toggle and its mark too: its last line, whichever holds it
    const bottom = Math.max(...textsIn(labelCell, GLYPHS).map((n) => lineOf(n, true).bottom));
    if (columns) {
      const d = mid - lineOf(words[0]).mid;
      if (Math.abs(d) > 0.5)
        add(
          "form-row",
          row,
          `in two columns, the label's first line ${round(Math.abs(d))} px ${d > 0 ? "above" : "below"} the control's`,
        );
    } else if (stacked && Math.abs(edge - bottom - 6) > 0.5)
      add("form-row", row, `stacked, the label ${round(edge - bottom)} px above the control (6 wanted)`);
    if (glyph !== null) {
      const g = glyph.getBoundingClientRect();
      const off = g.top + g.height / 2 - mid;
      if (Math.abs(off) > 1)
        add(
          "form-row",
          row,
          `its check's box ${round(Math.abs(off))} px ${off > 0 ? "below" : "above"} its words' first line` +
            (stacked ? `, ${round(g.top - bottom)} px under the label` : ""),
        );
    }
  }

  // — marks: a kind's mark that informs nothing —
  const CONFIG = "[data-config-mode], [data-slot=form-row], [data-config-row]";
  const runs = document.querySelector("[data-phone-keys]") !== null;
  for (const el of els) {
    const texts = ownText(el);
    if (texts.length === 0) continue;
    const all = el.textContent.replace(/\s+/g, " ");
    // the innermost element holding a legend's words: "Live: at once · On restart: next start · …"
    if (/: at once\b/.test(all) && /: next start\b/.test(all)) {
      add("marks", el, "a legend of the marks");
      continue;
    }
    if (el.closest(CONFIG) === null || el.closest("[data-kinds-note]") !== null) continue;
    const own = texts
      .map((n) => n.textContent)
      .join("")
      .trim();
    if (own === "Live" || own === "Fixed") add("marks", el, `"${own}" marks the norm`);
    else if (own === "On restart") {
      const mode = el.closest("[data-config-mode]")?.getAttribute("data-config-mode") ?? (runs ? "running" : "new");
      if (mode !== "running") add("marks", el, `"On restart" where nothing runs`);
      else if (el.closest("[data-slot=badge]") !== null) add("marks", el, `"On restart" as a chip`);
    }
  }

  // — panel-head: one line under a panel's head, level with the line of the rail beside it —
  /** The horizontal lines `el` draws, each `{ y, left, right }`: a border, an inset shadow's edge, the element itself
   *  as a hairline, a positioned pseudo-element as one. */
  const hLines = (el) => {
    const r = el.getBoundingClientRect();
    const s = css(el);
    const out = [];
    const line = (y, left = r.left, right = r.right) => out.push({ y, left, right });
    for (const [k, y] of [
      ["Top", r.top + px(s.borderTopWidth) / 2],
      ["Bottom", r.bottom - px(s.borderBottomWidth) / 2],
    ])
      if (px(s[`border${k}Width`]) > 0 && alphaOf(s[`border${k}Color`]) > 0) line(y);
    if (s.boxShadow !== "none")
      for (const sh of listOf(s.boxShadow)) {
        if (!/\binset\b/.test(sh)) continue;
        const m = /(-?[\d.]+)px\s+(-?[\d.]+)px(?:\s+(-?[\d.]+)px)?/.exec(sh);
        if (!m || Number(m[1]) !== 0 || Number(m[2]) === 0 || Number(m[3] ?? 0) !== 0) continue;
        if (alphaOf(sh.slice(0, m.index).trim() || "currentcolor") === 0) continue;
        const y = Number(m[2]);
        line(y > 0 ? r.top + y / 2 : r.bottom + y / 2);
      }
    if (r.height <= 2 && r.width >= 8 && alphaOf(s.backgroundColor) > 0) line(r.top + r.height / 2);
    if (s.position !== "static") {
      const p = padBox(el);
      for (const k of ["::before", "::after"]) {
        const q = getComputedStyle(el, k);
        const h = px(q.height);
        if (q.content === "none" || q.position !== "absolute" || h <= 0 || h > 2 || alphaOf(q.backgroundColor) === 0)
          continue;
        const top = q.top !== "auto" ? p.top + px(q.top) : p.bottom - px(q.bottom) - h;
        const left = q.left !== "auto" ? p.left + px(q.left) : p.left;
        line(top + h / 2, left, left + px(q.width));
      }
    }
    return out;
  };
  const drawnAt = (el) => {
    const r = el.getBoundingClientRect();
    // a hairline is decoration (aria-hidden), and still drawn
    return (
      r.width >= 1 &&
      r.height > 0 &&
      el.closest("[data-phone-keys], [data-scene-host], [inert]") === null &&
      (el.checkVisibility?.({ visibilityProperty: true }) ?? true)
    );
  };
  for (const head of els.filter((e) => e.matches("[data-slot=panel-header]"))) {
    const hr = head.getBoundingClientRect();
    const scope = head.parentElement;
    /** Inside a scroller after the head: it scrolls under the head's line and is not the head's. */
    const scrolled = (e) => {
      for (let a = e.parentElement; a && a !== scope; a = a.parentElement)
        if (/auto|scroll/.test(css(a).overflowY)) return true;
      return false;
    };
    const after = [...(scope?.querySelectorAll("*") ?? [])].filter(
      (e) => !head.contains(e) && head.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_FOLLOWING && !scrolled(e),
    );
    const ys = [head, ...after]
      .filter(drawnAt)
      .flatMap(hLines)
      .filter(
        (l) =>
          l.y >= hr.bottom - 2 &&
          l.y <= hr.bottom + 6 &&
          Math.min(l.right, hr.right) - Math.max(l.left, hr.left) >= hr.width / 2,
      )
      .map((l) => l.y)
      .sort((a, b) => a - b);
    const distinct = ys.filter((y, i) => i === 0 || y - ys[i - 1] >= 0.75);
    if (distinct.length > 1)
      add("panel-head", head, `${distinct.length} lines under it, at ${distinct.map(round).join(" and ")} px`);
    const rail = [...document.querySelectorAll("[data-menu=rail]")].find((n) => {
      const q = n.getBoundingClientRect();
      return shown(n) && Math.abs(q.right - hr.left) <= 2 && q.top <= hr.top + 2 && q.bottom >= hr.bottom;
    });
    if (!rail) continue;
    const rt = rail.getBoundingClientRect().top;
    const railYs = [rail, ...rail.querySelectorAll("*")]
      .filter(drawnAt)
      .flatMap(hLines)
      .filter((l) => l.right - l.left >= 8 && l.y > rt + 4)
      .map((l) => l.y)
      .sort((a, b) => a - b);
    const headY = distinct[0] ?? hr.bottom;
    if (railYs.length > 0 && Math.abs(railYs[0] - headY) > 0.5)
      add("panel-head", head, `its line at ${round(headY)} px, the rail's at ${round(railYs[0])} px`);
  }

  // — fit: the phone at Fit stands whole in its stage —
  const atFit = (() => {
    try {
      return window.__ngfxe?.state?.()?.phone?.fit === true;
    } catch {
      return false;
    }
  })();
  if (atFit)
    for (const el of document.querySelectorAll("[data-phone-scroll]")) {
      if (skip(el) || !shown(el)) continue;
      const extra = el.scrollWidth - el.clientWidth;
      if (extra > 1) add("fit", el, `scrolls sideways by ${extra} px at Fit`);
    }

  // — bar: the status bar's items each where it is drawn, none over another, none past the bar's ends —
  /** Where `el` is drawn: its own box and all it holds, each as far as the clipping ancestors between it and `el`
   *  let it show (a word spilling out of its box counts where it spills; an ellipsised text only as far as its box). */
  const drawn = (el) => {
    const r = el.getBoundingClientRect();
    let box = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    const clipOf = (node) => {
      const c = { left: -Infinity, top: -Infinity, right: Infinity, bottom: Infinity };
      for (let a = node.parentElement; a; a = a.parentElement) {
        const s = css(a);
        const p = padBox(a);
        if (s.overflowX !== "visible") {
          c.left = Math.max(c.left, p.left);
          c.right = Math.min(c.right, p.right);
        }
        if (s.overflowY !== "visible") {
          c.top = Math.max(c.top, p.top);
          c.bottom = Math.min(c.bottom, p.bottom);
        }
        if (a === el) break;
      }
      return c;
    };
    const join = (q, c) => {
      const left = Math.max(q.left, c.left);
      const right = Math.min(q.right, c.right);
      const top = Math.max(q.top, c.top);
      const bottom = Math.min(q.bottom, c.bottom);
      if (right - left < 0.5 || bottom - top < 0.5) return;
      box = {
        left: Math.min(box.left, left),
        top: Math.min(box.top, top),
        right: Math.max(box.right, right),
        bottom: Math.max(box.bottom, bottom),
      };
    };
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      if (n.nodeType === 3) {
        if (n.textContent.trim() === "" || skip(n.parentElement)) continue;
        const rg = document.createRange();
        rg.selectNodeContents(n);
        const c = clipOf(n);
        for (const q of rg.getClientRects()) if (q.width >= 1) join(q, c);
      } else if (!(n instanceof SVGElement && n.tagName !== "svg") && !skip(n) && shown(n)) {
        join(n.getBoundingClientRect(), clipOf(n));
      }
    }
    return box;
  };
  // its items: the hint's words, each child of the meters' row but its separators (a meter, the clock, LIVE, the
  // not-kept mark), the Diagnostics mark
  const BAR_ITEMS = "[data-hint-words], [data-meters] > :not([data-sep]), #ngfxe-diag-mark";
  for (const bar of document.querySelectorAll("footer[data-status-bar]")) {
    if (skip(bar) || !shown(bar)) continue;
    const found = [...bar.querySelectorAll(BAR_ITEMS)];
    const items = found
      .filter((el) => !skip(el) && shown(el))
      .sort((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1))
      .map((el) => ({ el, name: words(el) || tag(el), box: drawn(el) }));
    const own = padBox(bar);
    const r = bar.getBoundingClientRect();
    // what joins the bar's end (a stage's controls), on the bar's row
    const end =
      [...document.querySelectorAll("[data-status-bar-end]")]
        .filter((e) => !skip(e) && shown(e))
        .map((e) => e.getBoundingClientRect())
        .find((q) => q.top < r.bottom && q.bottom > r.top) ?? null;
    for (const f of overlaps(items, { left: own.left, right: own.right }, end)) add("bar", items[f.item].el, f.detail);
  }

  return out;
}

/** The detectors' script for a page (`p.eval`): its findings, as JSON. */
export const VISUAL_CHECKS = `JSON.stringify((${visualChecks.toString()})(${ringReach.toString()}, ${barOverlaps.toString()}, ${contrastRatio.toString()}, ${sideEdges.toString()}, ${ringBeside.toString()}))`;
