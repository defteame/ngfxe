// SPDX-License-Identifier: MPL-2.0
// The collector's mark on the page: a small "Diagnostics on"; a tap shows what is sent and where, another hides it. A
// development build's only, like the collector. It stands in the page's bottom bar, in its flow, where the bar offers
// it a place (`data-diag-slot`: Home's status bar, the running phone's, the phone's bar on a phone's window:
// `../features/chrome/DiagSlot.tsx`), so the bar makes room for it instead of the mark covering what the bar says.
// Where no bar is drawn (the start's failure, the page before the app draws) it sits at the window's bottom-left
// corner. In a bar it is an item like the others, the bar's ghost button (hover, press and a finger's hit area): its sign
// and its words, or its sign alone where the place says so. In the corner it is a small chip over the page with the same
// hover and press. It follows the bars as the page changes, and what it sends opens over the page beside
// that bar, wherever it stands.

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";
import { boxOf } from "@ngfxe/ui-kit/frame";

/** The mark's words. */
export const MARK = "Diagnostics on";

/** What a tap shows. */
export const WHAT =
  "This development build sends diagnostics to ngfxe's development server: the browser and device, the emulator's " +
  "speed and memory, the page's frames, errors, and a session that ended unexpectedly. A random id for this visit " +
  "only; nothing you typed, no files, no account.";

/** Where a bar offers the mark its place; one with no room for words is `[data-diag-slot="sign"]`. */
export const SLOT = "[data-diag-slot]";

/** The mark's sign (Lucide's `stethoscope`), drawn as the bars' other signs. */
const SIGN =
  "M11 2v2M5 2v2M5 3H4a2 2 0 0 0-2 2v4a6 6 0 0 0 12 0V5a2 2 0 0 0-2-2h-1M8 15a6 6 0 0 0 12 0v-3M18 10a2 2 0 1 0 4 0a2 2 0 1 0-4 0";

/** The mark's look in the window's corner. Its colours are the page's tokens as the theme sets them (`--popover`; the
 *  kit's `--color-*` names belong to its classes and are unset on the page). */
const LOOK =
  "font:500 10px/1.2 var(--font-sans,system-ui);padding:2px 6px;border:0;border-radius:var(--radius-sm);" +
  "cursor:pointer;white-space:nowrap";
/** In a bar: the bar's ghost button, as high as the kit's meter, its room on either side the bar's
 *  (`../features/chrome/StatusBar.module.css`), its words its title where they aren't shown. Its band is the kit's small
 *  item's (`hit: "item"`: a finger's 44 px where one can touch, nothing past it under a fine pointer), reaching up from
 *  its foot, never past the window's foot under the bar. */
const BAR_CLASS = cn(
  interactive({ hit: "item", focus: "inside", fill: "quiet", icon: "xs" }),
  "inline-flex h-[calc(var(--spacing-control-sm)-0.25rem)] shrink-0 items-center gap-1.5 rounded-md text-note whitespace-nowrap text-muted-foreground transition-colors after:top-auto after:bottom-0 after:translate-y-0 hover:text-foreground",
  "[&>span]:in-data-[diag-slot=sign]:hidden",
);
const IN_BAR = "position:relative";
/** No bar: the window's corner, over the page, a chip of the popover's colours, with the kit's hover and press, its
 *  focus ring and a small item's band (its colours as classes, so the fills win over them). */
const CORNER =
  `${LOOK};position:fixed;left:calc(4px + var(--safe-left));` +
  "bottom:calc(4px + var(--safe-bottom));z-index:2147483646";
const CORNER_CLASS = cn(
  interactive({ hit: "item", focus: "inside", fill: "quiet" }),
  "bg-popover text-popover-foreground shadow-menu [&>svg]:hidden",
);
/** The words' look and place: 4 px above the mark's bar, from the mark's left edge, moved left as far as the window's
 *  right edge needs, 4 px clear of either edge, wherever the mark stands (a bar's end, its middle, the corner); beside a
 *  bar that stands upright, their foot at the mark's. In the page's own terms, the fixed box's 100 % being the window's,
 *  so no window size is read (a platform branch is the layout's alone); the mark's place and the words' width are set as
 *  they open (`openBeside`). */
const NOTE =
  "position:fixed;z-index:2147483646;max-width:min(320px,calc(var(--view-w)*0.9));font:400 12px/1.4 var(--font-sans,system-ui);" +
  "padding:8px 10px;border-radius:var(--radius-md);background-color:var(--popover);" +
  "color:var(--popover-foreground);box-shadow:var(--shadow-menu);" +
  "bottom:calc(100% - var(--mark-top,0px) + 4px);" +
  "left:clamp(4px,var(--mark-left,0px),calc(100% - var(--note-width,0px) - 4px))";

/** Puts the shown words where `NOTE` says, by the mark `b`'s place now: their width is measured first from the window's
 *  left edge, where they are widest. */
function openBeside(note: HTMLElement, b: HTMLElement): void {
  const mark = boxOf(b);
  const bar = boxOf(b.closest("footer") ?? b);
  const set = (name: string, px: number) => {
    note.style.setProperty(name, `${String(px)}px`);
  };
  set("--mark-left", 0);
  set("--note-width", 0);
  const w = note.offsetWidth;
  set("--note-width", w);
  if (bar.height <= bar.width) {
    set("--mark-top", bar.top);
    set("--mark-left", mark.left);
    return;
  }
  set("--mark-top", Math.max(mark.bottom, note.offsetHeight) + 4);
  set("--mark-left", bar.left > w ? bar.left - w - 4 : bar.right + 4);
}

function signOf(doc: Document): SVGSVGElement {
  const NS = "http://www.w3.org/2000/svg";
  const svg = doc.createElementNS(NS, "svg");
  for (const [k, v] of Object.entries({
    viewBox: "0 0 24 24",
    width: "16",
    height: "16",
    fill: "none",
    stroke: "currentColor",
    "stroke-width": "2",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "aria-hidden": "true",
    class: "lucide",
  }))
    svg.setAttribute(k, v);
  const path = doc.createElementNS(NS, "path");
  path.setAttribute("d", SIGN);
  svg.append(path);
  return svg;
}

/** Puts the mark on `doc`'s page (once): returns its removal. */
export function showMark(doc: Document): () => void {
  if (doc.getElementById("ngfxe-diag-mark")) return () => undefined;
  const b = doc.createElement("button");
  b.id = "ngfxe-diag-mark";
  b.type = "button";
  const words = doc.createElement("span");
  words.textContent = MARK;
  b.append(signOf(doc), words);
  // its words, where a bar has room for the sign alone
  b.title = MARK;
  b.setAttribute("aria-label", `${MARK}: what it sends`);
  const note = doc.createElement("div");
  note.id = "ngfxe-diag-note";
  note.hidden = true;
  note.textContent = WHAT;
  note.setAttribute("role", "note");
  note.style.cssText = NOTE;
  b.addEventListener("click", () => {
    note.hidden = !note.hidden;
    if (!note.hidden) openBeside(note, b);
  });
  doc.body.append(note);
  let placed = false;
  /** The mark where it belongs now: in the bar's place, else in the corner. With its bar's place still on the page
   *  there is nothing to do (the page changes often while a phone runs, so this is all most changes cost); taken off
   *  the page itself (not with its bar), it stays off. */
  const place = () => {
    const at = b.parentElement;
    if (at?.matches(SLOT) === true && at.isConnected) return;
    if (at === null && placed) {
      watch.disconnect();
      note.remove();
      return;
    }
    placed = true;
    const slot = doc.querySelector(SLOT);
    if (slot) {
      b.className = BAR_CLASS;
      b.style.cssText = IN_BAR;
      slot.append(b);
    } else if (at !== doc.body) {
      b.className = CORNER_CLASS;
      b.style.cssText = CORNER;
      doc.body.append(b);
    }
    // where it moved, its open words move with it
    if (!note.hidden) openBeside(note, b);
  };
  place();
  const watch = new MutationObserver(place);
  watch.observe(doc.body, { childList: true, subtree: true });
  return () => {
    watch.disconnect();
    b.remove();
    note.remove();
  };
}
