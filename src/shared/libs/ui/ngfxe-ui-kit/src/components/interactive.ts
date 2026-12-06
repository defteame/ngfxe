// SPDX-License-Identifier: MPL-2.0
// The recipe every kit control shares (`docs/architecture/ui.md#outlines`, focus): one focus ring, one line
// (`--focus-width` on the control's edge at `--focus-offset`, over its own line or round its fill;
// `--focus-offset-apart` from a button's fill in the ring's own hue, or round bare words or a glyph with no edge or
// fill of their own, the ground between; `--focus-offset-inset` inside a row or menu item, where a list's edge would
// clip it); the hit area round a small control (`--spacing-hit`, 44 px where a finger can touch; `--spacing-hit-text`
// round a link in text); the hover and pressed steps (`--hover` under the pointer, `--pressed` while held, set on
// pointerdown so a tap shows at once), laid over what the control rests on, so a chosen one keeps its tint; a field's
// ring red while it is invalid, a check's, a radio's and a switch's on their edge while empty and apart once filled in
// the ring's hue (as a button's fill: on the fill it would only grow the mark); disabled dimmed to `--opacity-disabled` with the pointer kept, all but its note (its reason, at full strength);
// icons at the control's size, never pressed themselves. The gallery's still states (`demo-hover`, `demo-focus`) draw
// hover and ring beside the real ones. Use: `cn(interactive({…}), "…")`. The ring names its style (`outline-solid`)
// beside its width, because the base's `outline-none` sets Tailwind's outline-style variable to none, and a width alone
// would draw no ring.

import { cva } from "class-variance-authority";

export const interactive = cva("outline-none [&_svg]:pointer-events-none [&_svg]:shrink-0", {
  variants: {
    /** The focus ring: on the control's edge (over its line, round its fill), apart from a fill in the ring's hue (a
     *  primary button's) or from bare words or a glyph (a section's head, a plain disclosure, an info toggle), or inside
     *  it (a row, a menu item, a segment, a tab, a tile). */
    focus: {
      outside:
        "focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset) focus-visible:outline-ring focus-visible:outline-solid demo-focus:outline-(length:--focus-width) demo-focus:outline-offset-(--focus-offset) demo-focus:outline-ring demo-focus:outline-solid",
      apart:
        "focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset-apart) focus-visible:outline-ring focus-visible:outline-solid demo-focus:outline-(length:--focus-width) demo-focus:outline-offset-(--focus-offset-apart) demo-focus:outline-ring demo-focus:outline-solid",
      /** a field: on its edge, the destructive colour while it is invalid */
      field:
        "focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset) focus-visible:outline-ring focus-visible:outline-solid aria-invalid:focus-visible:outline-destructive demo-focus:outline-(length:--focus-width) demo-focus:outline-offset-(--focus-offset) demo-focus:outline-ring demo-focus:outline-solid",
      inside:
        "focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset-inset) focus-visible:outline-ring focus-visible:outline-solid demo-focus:outline-(length:--focus-width) demo-focus:outline-offset-(--focus-offset-inset) demo-focus:outline-ring demo-focus:outline-solid",
    },
    /** The invisible hit area: 44 px where a finger can touch (none under a fine pointer alone); `text`, a link's in a
     *  line of words (its line plus `--spacing-hit-text` above and below, a little to each side, since an inline
     *  link's box is shorter than its line); `item`, a small item's in a bar (a target's height, centred, where a
     *  finger can touch; its own box under a fine pointer, where a band past a bar at the window's edge would make the
     *  page scroll). */
    hit: {
      true: "relative after:absolute after:-inset-(--spacing-hit) after:content-['']",
      text: "relative after:absolute after:-inset-x-1 after:top-[min(0px,50%-var(--text-note--line-height)/2-var(--spacing-hit-text))] after:h-[max(100%,var(--text-note--line-height)+2*var(--spacing-hit-text))]",
      item: "relative after:absolute after:inset-x-0 after:top-1/2 after:h-[max(100%,min(var(--spacing-target),100%+1000*var(--spacing-hit)))] after:-translate-y-1/2",
      false: "",
    },
    /** Its fills: the hover and pressed steps laid over whatever it rests on (a chosen one's tint stays under them), or
     *  none (the control has its own). */
    fill: {
      quiet: "not-disabled:hover:overlay-hover pressed:overlay-pressed demo-hover:overlay-hover",
      none: "",
    },
    /** Dimmed while it cannot act, all but its note (`dim-off`: why it is off stays readable). */
    dim: {
      true: "disabled:dim-off",
      false: "",
    },
    /** Its icons' size, where an icon has none of its own. */
    icon: {
      sm: "[&_svg:not([class*='size-'])]:size-icon-sm",
      xs: "[&_svg:not([class*='size-'])]:size-icon-xs",
      none: "",
    },
  },
  defaultVariants: { focus: "outside", hit: false, fill: "none", dim: true, icon: "sm" },
});
