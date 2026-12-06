// SPDX-License-Identifier: MPL-2.0
// The focus for an element a navigation is about to draw.

/** How many frames to look for the element. */
const FRAMES = 10;

/** Focuses the first element `selector` names: at once if it is drawn, else in one of the next frames. */
export function focusWhenDrawn(selector: string, options?: FocusOptions): void {
  let frames = FRAMES;
  const step = () => {
    const el = document.querySelector<HTMLElement>(selector);
    if (el !== null) el.focus(options);
    else if (--frames > 0) requestAnimationFrame(step);
  };
  step();
}
