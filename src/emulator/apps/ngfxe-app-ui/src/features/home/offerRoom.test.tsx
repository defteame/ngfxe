// SPDX-License-Identifier: MPL-2.0
// The room Home's scroller leaves at its foot for the install offer (`./offerRoom.ts`), on boxes placed by hand (the
// tests' page lays nothing out: each box's top and bottom are its `data-t` and `data-b`).

import { act, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installStore } from "../../store/install";
import { resized, watchResizes, Watcher } from "../../test/resize";
import { useOfferRoom } from "./offerRoom";

/** A scroller with its foot at 812 px (a 390 x 844 window less Home's status bar), saying the room it leaves. */
function Scroller() {
  const main = useRef<HTMLElement>(null);
  const room = useOfferRoom(main);
  return <main ref={main} data-t={56} data-b={812} data-room={room} />;
}

/** The scroller's room now, px. */
const room = () => Number(screen.getByRole("main").dataset.room);

/** An offer on the page from `t` to `b`, px. */
function offerAt(t: number, b: number): HTMLElement {
  const el = document.createElement("aside");
  el.dataset.t = String(t);
  el.dataset.b = String(b);
  document.body.append(el);
  return el;
}

/** The offer shown (its box told to the store, as the offer tells it), or gone. */
function shown(el: HTMLElement | null) {
  act(() => {
    installStore.setState({ offerBox: el });
  });
}

beforeEach(() => {
  watchResizes();
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const t = Number(this.getAttribute("data-t") ?? 0);
    const b = Number(this.getAttribute("data-b") ?? 0);
    return new DOMRect(0, t, 390, b - t);
  });
  installStore.setState({ offerBox: null });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  installStore.setState({ offerBox: null });
  for (const el of document.querySelectorAll("aside")) el.remove();
});

describe("the room Home's scroller leaves for the install offer", () => {
  it("is none while no offer shows", () => {
    render(<Scroller />);
    expect(room()).toBe(0);
  });

  it("is what of the scroller the offer covers, rounded up, once it shows", () => {
    render(<Scroller />);
    // the offer 12 px above the scroller's foot, 144.5 px tall: its top at 655.5
    shown(offerAt(655.5, 800));
    expect(room()).toBe(157);
  });

  it("is measured again as the offer or the scroller changes size, and as the window does", () => {
    render(<Scroller />);
    const offer = offerAt(656, 800);
    shown(offer);
    expect(room()).toBe(156);
    // the offer's words wrapped to one more line
    offer.dataset.t = "636";
    resized();
    expect(room()).toBe(176);
    // the window turned: the scroller's foot at 358, the offer's top at 202
    screen.getByRole("main").dataset.b = "358";
    offer.dataset.t = "202";
    offer.dataset.b = "346";
    resized();
    expect(room()).toBe(156);
    // a browser's toolbar gone: the offer 40 px lower, the scroller as it was (no size changed: the window's resize)
    offer.dataset.t = "242";
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(room()).toBe(116);
  });

  it("is none where the offer stands clear of the scroller, and once it goes", () => {
    render(<Scroller />);
    shown(offerAt(812, 900));
    expect(room()).toBe(0);
    shown(offerAt(656, 800));
    expect(room()).toBe(156);
    shown(null);
    expect(room()).toBe(0);
    // nothing watched once it is gone
    expect(Watcher.all.every((w) => w.els.size === 0)).toBe(true);
  });
});
