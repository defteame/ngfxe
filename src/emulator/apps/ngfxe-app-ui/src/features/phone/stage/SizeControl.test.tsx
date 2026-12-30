// SPDX-License-Identifier: MPL-2.0
// The size control at the end of the bar under the stage (*Screen size*: Smaller screen, the size's menu, Larger
// screen): its steps, "as large as fits" and the real size (none for a drawn phone), with a line that a browser's real
// size is approximate (none in the desktop app, whose monitor says its DPI).

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { type Harness, renderIn, setWindowWidth, testPhoneUi } from "../../../test/harness";
import { PhoneUiContext } from "../PhoneUi";
import { SizeControl } from "./SizeControl";
import { runningPhone } from "../../../test/app";

afterEach(() => {
  vi.unstubAllGlobals();
  setWindowWidth(1024, { resize: false });
});

/** A phone running in a window `width` wide. */
function phone(width = 1440): Promise<Harness> {
  setWindowWidth(width, { resize: false });
  return runningPhone("dies/ab12-0100/r3/final.nor");
}

describe("the size control", () => {
  it("steps the scale, says the size, and takes as large as fits back", async () => {
    const h = await phone();
    const user = userEvent.setup();
    // the stage measured as a room of 4× (the view measures it again only when the room changes)
    act(() => {
      h.store.getState().placeScale({ fit: 4, real: null, tall: false }, true);
    });
    const group = screen.getByRole("group", { name: "Screen size" });
    const smaller = within(group).getByRole("button", { name: "Smaller screen" });
    const larger = within(group).getByRole("button", { name: "Larger screen" });
    const size = within(group).getByRole("button", { name: /^Size: / });
    expect(size).toHaveAccessibleName("Size: Fit (4×)");
    await user.click(larger);
    expect(h.store.getState().phone).toMatchObject({ scale: 5, size: { n: 5, above: true } });
    expect(size).toHaveTextContent("5×");
    await user.click(smaller);
    await user.click(smaller);
    expect(h.store.getState().phone).toMatchObject({ scale: 3, size: { n: 3, above: false } });
    // the menu: as large as fits back; the real size none for the drawn phone; a browser's real size about it
    await user.click(size);
    const menu = await screen.findByRole("menu", { name: /^Size: / });
    const real = within(menu).getByRole("menuitemradio", { name: /Real size/ });
    expect(real).toHaveAttribute("aria-disabled", "true");
    expect(real).toHaveTextContent("not measured");
    expect(menu.querySelector("[data-size-note]")).toHaveTextContent(/^Approximate on this screen\.$/);
    await user.click(within(menu).getByRole("menuitemradio", { name: /^Fit/ }));
    expect(h.store.getState().phone).toMatchObject({ scale: 4, size: "fit" });
    expect(size).toHaveTextContent("Fit");
  });

  it("folds into its one button where whole it would stand over a key: the steps in its menu", async () => {
    const h = await phone();
    const p = h.store.getState().phone;
    if (!p) throw new Error("no phone");
    act(() => {
      h.store.getState().placeScale({ fit: 4, real: null, tall: true }, true);
    });
    const ui = testPhoneUi();
    const view = renderIn(
      h,
      <TooltipProvider>
        <PhoneUiContext value={ui}>
          <SizeControl phone={h.store.getState().phone ?? p} compact />
        </PhoneUiContext>
      </TooltipProvider>,
    );
    const group = within(view.container).getByRole("group", { name: "Screen size" });
    expect(
      within(group)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label")),
    ).toEqual(["Size: Fit (4×)"]);
    const user = userEvent.setup();
    await user.click(within(group).getByRole("button", { name: /^Size: / }));
    const menu = await screen.findByRole("menu");
    await user.click(within(menu).getByRole("menuitem", { name: /Larger/ }));
    expect(h.store.getState().phone).toMatchObject({ scale: 5, size: { n: 5, above: true } });
  });

  it("stops at the ends: no smaller than 1×, no larger than 8×, the keyboard left on the step", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const group = screen.getByRole("group", { name: "Screen size" });
    for (const [name, last] of [
      ["Smaller screen", 1],
      ["Larger screen", 8],
    ] as const) {
      act(() => {
        h.store.getState().setScale(last);
      });
      const step = within(group).getByRole("button", { name });
      expect(step).toHaveAttribute("aria-disabled", "true");
      step.focus();
      await user.keyboard("{Enter}");
      expect(h.store.getState().phone?.scale).toBe(last);
      expect(step).toHaveFocus();
    }
  });

  it("steps by Ctrl and the wheel over the stage, and keeps the page's zoom from it", async () => {
    const h = await phone();
    const area = document.querySelector<HTMLElement>("[data-stage-area]");
    const before = h.store.getState().phone?.scale ?? 0;
    // a wheel's event with its fields as a browser gives them (the test's DOM keeps no modifier of a wheel's own)
    const wheel = (deltaY: number, ctrlKey = true) => {
      const e = new Event("wheel", { bubbles: true, cancelable: true });
      Object.defineProperties(e, { deltaY: { value: deltaY }, deltaMode: { value: 0 }, ctrlKey: { value: ctrlKey } });
      return area?.dispatchEvent(e) ?? true;
    };
    // a plain wheel scrolls; with Ctrl, a notch up is a step larger, the browser's zoom kept from it (the event
    // cancelled: its dispatch says false)
    expect(wheel(-100, false)).toBe(true);
    expect(h.store.getState().phone?.scale).toBe(before);
    let taken = true;
    act(() => {
      taken = wheel(-100);
    });
    expect(taken).toBe(false);
    expect(h.store.getState().phone?.scale).toBe(before + 1);
    // a trackpad's pinch: small moves add up to a step
    act(() => {
      for (let i = 0; i < 6; i++) wheel(12);
    });
    expect(h.store.getState().phone?.scale).toBe(before);
  });

  it("leaves two fingers and the wheel to the browser while its own zoom has the page larger", async () => {
    const h = await phone();
    const area = document.querySelector<HTMLElement>("[data-stage-area]");
    const before = h.store.getState().phone?.scale;
    // whether the browser keeps the event for itself
    const left = (type: string, fields: Record<string, unknown>) => {
      const e = Object.assign(new Event(type, { bubbles: true, cancelable: true }), fields);
      let kept = false;
      act(() => {
        kept = area?.dispatchEvent(e) ?? false;
      });
      return kept;
    };
    const fingers = [
      { clientX: 10, clientY: 10 },
      { clientX: 90, clientY: 90 },
    ];
    const all = () => [
      left("touchmove", { touches: fingers }),
      left("gesturestart", {}),
      left("wheel", { ctrlKey: true, deltaMode: 0, deltaY: -100 }),
    ];
    vi.stubGlobal("visualViewport", Object.assign(new EventTarget(), { scale: 1.8 }));
    expect(all()).toEqual([true, true, true]);
    expect(h.store.getState().phone?.scale).toBe(before);
    vi.stubGlobal("visualViewport", Object.assign(new EventTarget(), { scale: 1 }));
    expect(all()).toEqual([false, false, false]);
  });
});
