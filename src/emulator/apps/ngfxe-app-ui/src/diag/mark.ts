// SPDX-License-Identifier: MPL-2.0
// The collector's mark on the page: a small "Diagnostics on"; a tap shows what is sent and where, another hides it. A
// development build's only, like the collector. It stands in the page's bottom bar, in its flow, where the bar offers
// it a place (`data-diag-slot`: Home's status bar, the running phone's, the phone's bar on a phone's window:
// `../features/chrome/DiagSlot.tsx`), so the bar makes room for it instead of the mark covering what the bar says.
// Where no bar is drawn (the start's failure, the page before the app draws) it sits at the window's bottom-left
// corner. In a bar it is the bar's ghost button (its words, hover, press and a finger's hit area); in the corner a
// small chip over the page with the same hover and press. It follows the bars as the page changes, and its words open
// above it, wherever it stands.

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

/** Where a bar offers the mark its place. */
export const SLOT = "[data-diag-slot]";

/** The mark's look in the window's corner. Its colours are the page's tokens as the theme sets them (`--popover`; the
 *  kit's `--color-*` names belong to its classes and are unset on the page). */
const LOOK =
  "font:500 10px/1.2 var(--font-sans,system-ui);padding:2px 6px;border:0;border-radius:var(--radius-sm);" +
  "cursor:pointer;white-space:nowrap";
/** In a bar: the bar's ghost button, a line of its words tall, an item of its flow that gives way where the bar is
 *  short of room: cut short, never drawn past its box, its whole words its title. Its band is the kit's small item's
 *  (`hit: "item"`: a finger's 44 px where one can touch, nothing past it under a fine pointer), reaching up from its
 *  foot, never past the window's foot under the bar. */
const BAR_CLASS = cn(
  interactive({ hit: "item", focus: "inside", fill: "quiet" }),
  "inline-flex items-center rounded-md px-2 py-1.5 text-note whitespace-nowrap text-muted-foreground transition-colors after:top-auto after:bottom-0 after:translate-y-0 hover:text-foreground",
);
const IN_BAR = "position:relative;flex:0 1 auto;min-width:0";
/** No bar: the window's corner, over the page, a chip of the popover's colours, with the kit's hover and press, its
 *  focus ring and a small item's band (its colours as classes, so the fills win over them). */
const CORNER =
  `${LOOK};position:fixed;left:calc(4px + var(--safe-left));` +
  "bottom:calc(4px + var(--safe-bottom));z-index:2147483646";
const CORNER_CLASS = cn(
  interactive({ hit: "item", focus: "inside", fill: "quiet" }),
  "bg-popover text-popover-foreground shadow-menu",
);
/** The words' look and place: 4 px above the mark's top, from its left edge, moved left as far as the window's right
 *  edge needs, 4 px clear of either edge, wherever the mark stands (a bar's end, its middle, the corner). In the page's
 *  own terms, the fixed box's 100 % being the window's, so no window size is read (a platform branch is the layout's
 *  alone); the mark's place and the words' width are set as they open (`openAbove`). */
const NOTE =
  "position:fixed;z-index:2147483646;max-width:min(320px,calc(var(--view-w)*0.9));font:400 12px/1.4 var(--font-sans,system-ui);" +
  "padding:8px 10px;border-radius:var(--radius-md);background-color:var(--popover);" +
  "color:var(--popover-foreground);box-shadow:var(--shadow-menu);" +
  "bottom:calc(100% - var(--mark-top,0px) + 4px);" +
  "left:clamp(4px,var(--mark-left,0px),calc(100% - var(--note-width,0px) - 4px))";

/** Puts the shown words where `NOTE` says, by the mark `b`'s place now: their width is measured first from the window's
 *  left edge, where they are widest. */
function openAbove(note: HTMLElement, b: HTMLElement): void {
  const r = boxOf(b);
  note.style.setProperty("--mark-top", `${String(r.top)}px`);
  note.style.setProperty("--mark-left", "0px");
  note.style.setProperty("--note-width", "0px");
  note.style.setProperty("--note-width", `${String(note.offsetWidth)}px`);
  note.style.setProperty("--mark-left", `${String(r.left)}px`);
}

/** Puts the mark on `doc`'s page (once): returns its removal. */
export function showMark(doc: Document): () => void {
  if (doc.getElementById("ngfxe-diag-mark")) return () => undefined;
  const b = doc.createElement("button");
  b.id = "ngfxe-diag-mark";
  b.type = "button";
  // its words cut short in a bar short of room, the button's hit area round them uncut
  const words = doc.createElement("span");
  words.className = "min-w-0 truncate";
  words.textContent = MARK;
  b.append(words);
  // its whole words, where a bar cuts it short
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
    if (!note.hidden) openAbove(note, b);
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
    if (!note.hidden) openAbove(note, b);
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
