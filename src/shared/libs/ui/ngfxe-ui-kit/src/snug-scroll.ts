// SPDX-License-Identifier: MPL-2.0
// A box that scrolls only when it must (a dialog's or a sheet's body). Where its content overflows by no more than its
// end padding, the padding gives way, so a pixel or two of theme metrics never brings a scrollbar; beyond that it keeps
// its padding and scrolls. A box as tall as its content (a short dialog's body) that a control's hit band hangs past by
// no more than its padding grows its padding to hold the band instead. The padding is read from its own classes each
// time, so the density's and theme's values are restored. While it scrolls it carries `data-overflow`, by which a
// frame's head and foot draw their hairlines (`./components/dialog.tsx`).
//
// Sizes are watched without tripping the browser's loop check ("ResizeObserver loop completed with undelivered
// notifications"): the box by its border box (which its padding changes leave alone), its children by their content.
// Within a delivery only a box that overflows is changed, or a scrollbar would show for a frame. One that fits (its
// content shorter, its padding to be given back) waits for the next frame: the dialog around it grows by that padding,
// and whoever watches the dialog has been told its size already. What a change moves of what is watched here (the
// children's width where a scrollbar came or went) is watched afresh from the next frame too.

import { useLayoutEffect } from "react";

/** A box's end padding: its own (`padding`, px) where its content fits or overflows by more; else less the overflow. */
export function snugPadding(overflow: number, padding: number): number {
  return overflow > 0 && overflow <= padding ? padding - overflow : padding;
}

/** Holds the box `el` (a callback ref's: a dialog's body exists only while open) to `snugPadding` as it, its children
 *  and the window change size. The first fit is made before the frame it opens in is drawn. */
export function useSnugScroll(el: HTMLElement | null): void {
  useLayoutEffect(() => (el && typeof ResizeObserver !== "undefined" ? holdSnug(el) : undefined), [el]);
}

/** Watches `box` and its children's sizes, its end padding given way to an overflow within it; the undoing returned. */
function holdSnug(box: HTMLElement): () => void {
  let again = 0;
  /** Makes the box's end padding snug (or grows it for a hit band hanging past), sets `data-overflow` while it still
   *  scrolls; returns whether either changed. */
  const fit = (): boolean => {
    const held = box.style.paddingBottom;
    const was = box.hasAttribute("data-overflow");
    box.style.removeProperty("padding-bottom");
    const padding = parseFloat(getComputedStyle(box).paddingBottom) || 0;
    const over = box.scrollHeight - box.clientHeight;
    const set = (px: number) => {
      if (px === padding) box.style.removeProperty("padding-bottom");
      else box.style.paddingBottom = `${String(px)}px`;
    };
    const fits = () => box.scrollHeight - box.clientHeight <= 0;
    // its height to the fraction, whatever the frame around it is scaled by as it comes in
    const height = () => parseFloat(getComputedStyle(box).height);
    let scrolls = over > padding;
    if (over > 0 && !scrolls) {
      const cap = height();
      const snug = snugPadding(over, padding);
      set(snug);
      // the overflow comes in whole pixels, the room rarely does: the part of a pixel taken too much goes back, or the
      // box, and the dialog with it, would be that much lower than it was. A browser lays out in 64ths of a pixel,
      // rounded down, and tells them to three places
      const short = cap - height();
      if (short > 0 && short < 1) set(Math.ceil((snug + short) * 64 - 0.1) / 64);
      if (!fits()) {
        // the overflow is a hit band's (the box shrank with its padding): take its room into the padding where the box
        // grows with it; else leave it scrolling
        set(padding + over);
        if (!fits()) {
          set(padding);
          scrolls = true;
        }
      }
    }
    box.toggleAttribute("data-overflow", scrolls);
    return box.style.paddingBottom !== held || scrolls !== was;
  };
  const watch = () => {
    cancelAnimationFrame(again);
    again = 0;
    sizes.disconnect();
    sizes.observe(box, { box: "border-box" });
    for (const c of box.children) sizes.observe(c);
  };
  const sizes = new ResizeObserver(() => {
    const held = box.style.paddingBottom;
    const over = box.scrollHeight - box.clientHeight > 0;
    if (!fit()) return;
    // nothing to be seen of it before the next frame, and the box, higher or lower by it, is watched from outside too
    if (!over) box.style.paddingBottom = held;
    // the change made here may have moved what is watched: watch afresh from the next frame, never within this
    // delivery
    sizes.disconnect();
    if (again === 0) {
      again = requestAnimationFrame(() => {
        fit();
        watch();
      });
    }
  });
  const kids = new MutationObserver(() => {
    watch();
    fit();
  });
  // the window's height: a dialog's cap, which a body its content keeps shorter than it doesn't follow
  const resized = () => {
    fit();
  };
  watch();
  kids.observe(box, { childList: true });
  window.addEventListener("resize", resized);
  fit();
  return () => {
    cancelAnimationFrame(again);
    sizes.disconnect();
    kids.disconnect();
    window.removeEventListener("resize", resized);
    box.style.removeProperty("padding-bottom");
    box.removeAttribute("data-overflow");
  };
}
