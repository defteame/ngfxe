// SPDX-License-Identifier: MPL-2.0
// The design system's audits (`docs/architecture/ui.md#the-rules`), run inside a page as it stands, findings by kind.
// Every value is read from the page (each element's own tokens; a subtree in another density reads its own), never from
// a list, so a changed token does not break it.
// - `text`: a text's size and line height not a token pair (controls' type, page titles);
// - `height`: a control not at a token height (one of two or more lines at least the card's);
// - `icon`, `radius`: an icon's size or a control's corner not a token's;
// - `wrap`: a button's own words on two lines in a control's height;
// - under a finger (comfortable density, except a subtree given the compact one, like the gallery's compact board), the
//   desktop idioms: `target` (under 44 x 44 px, its box or hit area; a check's, radio's or switch's target is its row's
//   label), `tipOnly` (a name only a tooltip gives), `hint` (a shortcut shown), `hoverOnly` (an affordance shown on
//   hover alone), `dropdown` (a menu dropped under its trigger where a sheet belongs), `menubar` (a desktop menu bar).
//
// The phone itself (its keys and screen) and links in running text are not controls.

export const UI_AUDIT = `(() => {
  const rootPx = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  const px = (v) => {
    const t = (v || "").trim();
    if (t === "") return NaN;
    return t.endsWith("rem") ? parseFloat(t) * rootPx : parseFloat(t);
  };
  const tok = (el, name) => px(getComputedStyle(el).getPropertyValue(name));
  const near = (a, b) => Math.abs(a - b) < 0.6;
  // each corner token as this element's scope computes it (its own theme's, a calc() of another token resolved): a probe
  // inside it — beside it for a field, which holds no children — its corner set to the token. Tailwind keeps at run time
  // only the variables a class reads (\`@theme inline\` writes the rest into the classes): one it left out is the kit's
  // formula about \`--radius\`, as its sheet writes it
  const RADII = { sm: -4, md: -2, lg: 0, xl: 4 };
  const cornersOf = (el) =>
    Object.entries(RADII).map(([k, off]) =>
      getComputedStyle(el).getPropertyValue("--radius-" + k).trim() !== "" ? cornerOf(el, "--radius-" + k) : tok(el, "--radius") + off,
    );
  const cornerOf = (el, name) => {
    const probe = document.createElement("span");
    probe.style.cssText = "position:absolute;visibility:hidden;border-top-left-radius:var(" + name + ")";
    (el.matches("input, select, textarea") ? el.parentElement : el).appendChild(probe);
    const v = parseFloat(getComputedStyle(probe).borderTopLeftRadius);
    probe.remove();
    return v;
  };
  const TEXT = ["micro", "note", "body", "field", "title", "label", "card-title", "page-title", "section-title"];
  const HEIGHTS = ["control-sm", "control", "control-lg", "card", "input", "badge", "switch-h", "check", "tab-page", "row-page", "row-image", "target", "meter"];
  const findings = { text: [], height: [], icon: [], radius: [], wrap: [], target: [], tipOnly: [], hint: [], hoverOnly: [], dropdown: [], menubar: [] };
  const skip = (el) =>
    el.closest("[data-phone-keys], [data-scene-host], [data-audit='skip'], [aria-hidden='true'], pre, code, .sr-only, [data-sonner-toaster], [data-gallery-section='Colours']");
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) return false;
    const s = getComputedStyle(el);
    return s.visibility !== "hidden" && s.display !== "none" && Number(s.opacity) > 0.05;
  };
  const name = (el) => (el.getAttribute("aria-label") || el.textContent || el.getAttribute("title") || el.tagName).trim().replace(/\\s+/g, " ").slice(0, 48);
  const lines = (el) => {
    const tops = new Set();
    const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode()) {
      if (n.textContent.trim() === "") continue;
      const rg = document.createRange();
      rg.selectNodeContents(n);
      for (const q of rg.getClientRects()) if (q.width > 1) tops.add(Math.round(q.top / 4));
    }
    return tops.size;
  };
  // a page under a finger: its controls comfortable — the density the page was given (\`data-density\`), else the one
  // its window takes (compact under a mouse on a wide window: the kit's query)
  const given = document.body.closest("[data-density]")?.getAttribute("data-density");
  const comfortable = given ? given === "comfortable" : !matchMedia("(any-pointer: fine) and (min-width: 1024px)").matches;
  // the finger's idioms judged where a finger's density holds: a subtree given the compact one (the gallery's compact
  // board, beside the page's own) shows a pointer's controls whatever the page's
  const finger = (el) => comfortable && el.closest("[data-density]")?.getAttribute("data-density") !== "compact";
  for (const el of document.querySelectorAll("body *")) {
    if (skip(el) || !visible(el)) continue;
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim() !== "")) continue;
    const s = getComputedStyle(el);
    const fs = parseFloat(s.fontSize);
    const lh = s.lineHeight === "normal" ? fs * 1.2 : parseFloat(s.lineHeight);
    const ok = TEXT.some((t) => near(tok(el, "--text-" + t), fs) && near(tok(el, "--text-" + t + "--line-height"), lh));
    if (!ok) findings.text.push(fs + "/" + Math.round(lh * 10) / 10 + " " + name(el));
  }
  const controls = document.querySelectorAll(
    "button, [role='button'], input:not([type='hidden']):not([type='checkbox']):not([type='radio']):not([type='file']), select, [role='tab'], [role='menuitem'], [role='switch'], [role='radio'], [role='checkbox'], a[href]",
  );
  for (const el of controls) {
    if (skip(el) || !visible(el)) continue;
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    const inText = [...(el.parentElement?.childNodes ?? [])].some((n) => n.nodeType === 3 && n.textContent.trim() !== "");
    const inline = s.display === "inline" || el.matches("a[href]:not([data-slot])") || inText || !!el.closest("p, dd");
    if (inline) continue;
    const heights = HEIGHTS.map((t) => tok(el, "--spacing-" + t));
    heights.push(tok(el, "--spacing-control-sm") - 4);
    // a label's info toggle stands in its line of words, its box its glyph's
    if (el.matches("[data-slot='info-toggle']")) heights.push(tok(el, "--spacing-icon-xs"));
    const tall = lines(el) > 1 && r.height >= tok(el, "--spacing-card") - 0.6;
    if (!tall && !el.closest("[data-page-card]") && !heights.some((h) => near(h, r.height)))
      findings.height.push(Math.round(r.height) + " " + name(el));
    const rad = parseFloat(s.borderTopLeftRadius);
    if (rad > 0 && rad < 100 && !near(rad, r.height / 2) && !cornersOf(el).some((x) => near(x, rad)))
      findings.radius.push(rad + " " + name(el));
    if (el.matches("[data-slot='button'], [role='tab'], [role='menuitem'], [data-slot='cluster-button']") && r.height < tok(el, "--spacing-card") - 0.6) {
      const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let n = w.nextNode(); n; n = w.nextNode()) {
        if (n.textContent.trim() === "") continue;
        const rg = document.createRange();
        rg.selectNodeContents(n);
        if (new Set([...rg.getClientRects()].filter((q) => q.width > 1).map((q) => Math.round(q.top / 4))).size > 1) {
          findings.wrap.push(name(el));
          break;
        }
      }
    }
    if (finger(el)) {
      const after = getComputedStyle(el, "::after");
      const grow = after.content !== "none" && after.position === "absolute" ? Math.max(0, -parseFloat(after.top || "0")) : 0;
      const labelled = el.closest("label") || (el.id && document.querySelector('label[for="' + CSS.escape(el.id) + '"]'));
      if (!labelled && (r.width + 2 * grow < 43.5 || r.height + 2 * grow < 43.5))
        findings.target.push(Math.round(r.width) + "x" + Math.round(r.height) + " " + name(el));
      const label = (el.getAttribute("aria-label") || el.textContent || "").trim();
      if (label === "" && el.getAttribute("title")) findings.tipOnly.push(el.getAttribute("title").slice(0, 48));
    }
  }
  for (const svg of document.querySelectorAll("svg.lucide")) {
    if (skip(svg) || !visible(svg)) continue;
    const w = svg.getBoundingClientRect().width;
    if (!["icon", "icon-sm", "icon-xs"].some((t) => near(tok(svg, "--spacing-" + t), w))) findings.icon.push(Math.round(w * 10) / 10 + " " + name(svg.parentElement));
  }
  if (comfortable) {
    for (const k of document.querySelectorAll("kbd, [data-shortcut]")) if (visible(k) && !skip(k) && finger(k)) findings.hint.push(k.textContent.trim().slice(0, 20));
    for (const el of document.querySelectorAll("[class*='group-hover:opacity'], [class*='hover:opacity-100']")) if (!skip(el) && finger(el)) findings.hoverOnly.push(name(el));
    for (const el of document.querySelectorAll("[data-slot='dropdown-menu-content'], [data-slot='menubar-content']")) if (visible(el) && finger(el)) findings.dropdown.push(name(el));
    for (const el of document.querySelectorAll("[role='menubar']")) if (visible(el) && finger(el)) findings.menubar.push(name(el));
  }
  return JSON.stringify({ comfortable, findings });
})()`;

/** The findings of a page's audit (`UI_AUDIT`'s answer) less those `allowed` (kind → a test on a finding's words, for
 *  what a later change replaces, each with its reason). */
export function auditProblems(answer, allowed = {}) {
  const out = [];
  for (const [kind, list] of Object.entries(answer.findings)) {
    for (const f of list) if (!(allowed[kind]?.test(f) ?? false)) out.push(`${kind}: ${f}`);
  }
  return out;
}
