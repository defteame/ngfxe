// SPDX-License-Identifier: MPL-2.0
// What two fingers hold of the whole phone: the place between them, the phone's own edges no further than the stage's,
// and the stage scrolled for it as they lift.

import { describe, expect, it } from "vitest";

import { phoneHold } from "./phoneHold";

/** An element that lies where `at` says. */
function lying(at: () => DOMRect): HTMLElement {
  const el = document.createElement("div");
  el.getBoundingClientRect = at;
  return el;
}

/** A stage of 400 x 600 at 0, 50 with a phone twice as large on it, its display 200 x 100 from 300, 200 of the phone. */
function stage() {
  const scroller = lying(() => new DOMRect(0, 50, 400, 600));
  /** What of it is free, `bars` px less for its scroll bars. */
  const free = (bars: number) =>
    Object.defineProperties(scroller, {
      clientWidth: { value: 400 - bars, configurable: true },
      clientHeight: { value: 600 - bars, configurable: true },
    });
  free(0);
  scroller.scrollLeft = 200;
  scroller.scrollTop = 300;
  let size = 1;
  const phone = () => new DOMRect(-scroller.scrollLeft, 50 - scroller.scrollTop, 800 * size, 1200 * size);
  const box = lying(phone);
  lying(phone).append(box);
  const display = lying(() => {
    const { left, top } = phone();
    return new DOMRect(left + 300 * size, top + 200 * size, 200 * size, 100 * size);
  });
  return { scroller, box, display, free, grow: (k: number) => (size = k) };
}

describe("two fingers on the whole phone", () => {
  it("move it until its own edge is at the stage's, and the stage is scrolled there", () => {
    const { scroller, box, display } = stage();
    const hold = phoneHold(box, scroller, () => display);
    // the holder's own pixel that is between them
    expect(hold.takes({ x: 200, y: 350 })).toEqual({ x: 400, y: 600 });
    expect(hold.moved({ x: 250, y: 300 }, 1)).toEqual({ x: 50, y: -50 });
    hold.lays();
    expect([scroller.scrollLeft, scroller.scrollTop]).toEqual([150, 350]);
    // further than the phone reaches
    hold.takes({ x: 200, y: 350 });
    expect(hold.moved({ x: 900, y: 350 }, 1)).toEqual({ x: 150, y: 0 });
    hold.lays();
    expect([scroller.scrollLeft, scroller.scrollTop]).toEqual([0, 350]);
  });

  it("have the same place of its display between them when it is laid out larger", () => {
    const { scroller, box, display, grow } = stage();
    const hold = phoneHold(box, scroller, () => display);
    // the display's corner at 100, -50 and a quarter of it right and all of it down: 150, 50
    hold.takes({ x: 150, y: 50 });
    hold.moved({ x: 160, y: 70 }, 1.5);
    grow(1.5);
    hold.lays();
    const at = display.getBoundingClientRect();
    expect([at.left + at.width / 4, at.top + at.height]).toEqual([160, 70]);
  });

  it("take it back to where Fit had its display, whatever its box is at the size they come from", () => {
    const { scroller, box, display, free } = stage();
    const hold = phoneHold(box, scroller, () => display);
    // at Fit the display's middle at 200, 0: 0, -350 from the stage's
    hold.takes({ x: 150, y: 50 }, 3.1);
    // elsewhere, with scroll bars that Fit has not, and half as large back at Fit: the middle from 300, 100 to 200, 0
    free(8);
    scroller.scrollLeft = 100;
    scroller.scrollTop = 200;
    hold.takes({ x: 150, y: 50 });
    const by = hold.moved({ x: 170, y: 60 }, 0.5, 3.1);
    expect([150 + 150 * 0.5 + by.x, 50 + 50 * 0.5 + by.y]).toEqual([200, 0]);
    // another room's Fit: not known yet, so by the phone's box
    expect(hold.moved({ x: 170, y: 60 }, 0.5, 2.9)).toEqual(hold.moved({ x: 170, y: 60 }, 0.5));
  });

  it("have a place of the phone where no display is seen, and none under reduced motion's steps but the fingers' own", () => {
    const { scroller, box } = stage();
    const hold = phoneHold(box, scroller, () => null);
    expect(hold.moved({ x: 9, y: 9 }, 1)).toEqual({ x: 0, y: 0 });
    hold.lays();
    expect(scroller.scrollLeft).toBe(200);
    hold.takes({ x: 200, y: 350 });
    expect(hold.moved({ x: 900, y: 350 }, null)).toEqual({ x: 700, y: 0 });
  });
});
