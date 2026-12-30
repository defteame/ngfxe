// SPDX-License-Identifier: MPL-2.0
// The one bottom sheet: a panel (its handle, its name said) and a menu's action sheet under a finger (its title drawn,
// its rows, Cancel apart) are the same sheet — each an overlay open while drawn (a drawer, a menu), Cancel closing the
// action sheet. At a side of the page a panel is as tall as the page, follows a finger back to its side, and leaves one
// that goes down its rows alone.

import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { classesOf, cssOf } from "../components/css-test-utils";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../components/menu";
import { LayoutProvider } from "../layout";
import { openOverlays } from "../overlay";
import { PanelHeader } from "../components/panel-header";
import { BottomSheet, BottomSheetContent, useSheetSide, type SheetSide } from "./bottom-sheet";
import { Dialog } from "./dialog";

afterEach(cleanup);

const FINGER = { pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" } as const;

describe("the bottom sheet", () => {
  it("is a panel with its handle and its name said, a drawer among the overlays open", async () => {
    render(
      <BottomSheet open onOpenChange={() => undefined}>
        <BottomSheetContent title="My 6220" data-sheet="">
          <p>Inside</p>
        </BottomSheetContent>
      </BottomSheet>,
    );
    await waitFor(() => {
      expect(document.querySelector('[data-slot="drawer"]')).not.toBeNull();
    });
    expect(document.querySelector('[data-slot="drawer-handle"]')).not.toBeNull();
    expect(document.querySelector('[data-slot="drawer"]')?.hasAttribute("data-sheet")).toBe(true);
    expect(openOverlays().map((o) => o.kind)).toContain("drawer");
    // clipped at its corners and no scroller of its own: nothing moves its head out of sight
    const css = await cssOf(classesOf(document.querySelector('[data-slot="drawer"]')));
    expect(css).toMatch(/overflow: clip;/);
    expect(css).not.toMatch(/overflow(-[xy])?: (hidden|auto|scroll);/);
  });

  it("has no handle where told so: its content has another way to close it", async () => {
    render(
      <BottomSheet open onOpenChange={() => undefined}>
        <BottomSheetContent title="View" handle={false}>
          <button type="button">Close</button>
        </BottomSheetContent>
      </BottomSheet>,
    );
    await waitFor(() => {
      expect(document.querySelector('[data-slot="drawer"]')).not.toBeNull();
    });
    expect(document.querySelector('[data-slot="drawer-handle"]')).toBeNull();
    expect(screen.getByText("View")).toBeTruthy();
  });

  it("stands at once when drawn already open, and moves on the panels' spring after that and whenever it opens", async () => {
    const still = () => document.querySelector('[data-slot="drawer"]')?.classList.contains("transition-none");
    const sheet = (open: boolean) => (
      <BottomSheet open={open} onOpenChange={() => undefined} snapPoints={[0.62, 1]}>
        <BottomSheetContent title="Menu">
          <p>Inside</p>
        </BottomSheetContent>
      </BottomSheet>
    );
    render(sheet(true));
    expect(still()).toBe(true);
    await waitFor(() => {
      expect(still()).toBe(false);
    });
    cleanup();
    const later = render(sheet(false));
    later.rerender(sheet(true));
    expect(still()).toBe(false);
  });

  it("leaves an Escape to a dialog opened over it, and takes the next", async () => {
    function Both() {
      const [sheet, setSheet] = useState(true);
      const [dialog, setDialog] = useState(false);
      return (
        <BottomSheet open={sheet} onOpenChange={setSheet}>
          <BottomSheetContent title="My 6220">
            <button
              type="button"
              onClick={() => {
                setDialog(true);
              }}
            >
              Inside
            </button>
            <Dialog
              open={dialog}
              onClose={() => {
                setDialog(false);
              }}
              title="A picture"
            />
          </BottomSheetContent>
        </BottomSheet>
      );
    }
    render(<Both />);
    const escape = () => {
      act(() => {
        fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
      });
    };
    fireEvent.click(await screen.findByText("Inside"));
    await screen.findByRole("dialog", { name: "A picture" });
    escape();
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "A picture" })).toBeNull();
    });
    expect(screen.getByText("Inside")).toBeTruthy();
    escape();
    await waitFor(() => {
      expect(screen.queryByText("Inside")).toBeNull();
    });
  });

  it("leaves a press on a toast to the toast: its button taken at once, the sheet open", async () => {
    const changed: boolean[] = [];
    const pressed: string[] = [];
    render(
      <>
        <BottomSheet
          open
          onOpenChange={(o) => {
            changed.push(o);
          }}
        >
          <BottomSheetContent title="My 6230">
            <p>Inside</p>
          </BottomSheetContent>
        </BottomSheet>
        {/* a toast over the page beside the sheet, as the kit's toaster draws one */}
        <ol data-sonner-toaster="">
          <li data-sonner-toast="">
            <button
              type="button"
              onClick={() => {
                pressed.push("Show");
              }}
            >
              Show
            </button>
          </li>
        </ol>
      </>,
    );
    await screen.findByText("Inside");
    // the press outside is listened for from the next task on
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    // over the page under a modal sheet: not among the roles the sheet leaves to be read, but under the finger
    const show = screen.getByText("Show");
    fireEvent.pointerDown(show);
    fireEvent.mouseDown(show);
    fireEvent.pointerUp(show);
    fireEvent.mouseUp(show);
    fireEvent.click(show);
    expect(pressed).toEqual(["Show"]);
    expect(changed).toEqual([]);
    expect(screen.getByText("Inside")).toBeTruthy();
  });

  const drawer = () => {
    const el = document.querySelector<HTMLElement>('[data-slot="drawer"]');
    if (el === null) throw new Error("no sheet");
    return el;
  };
  function Where() {
    return <p>at the {useSheetSide()}</p>;
  }
  const at = (side: SheetSide, onOpenChange: (open: boolean) => void = () => undefined) => (
    <BottomSheet open onOpenChange={onOpenChange} snapPoints={[0.62, 1]} side={side}>
      <BottomSheetContent title="Menu" tall bleed>
        <PanelHeader title="My 6220" />
        <Where />
        <input aria-label="Name" />
      </BottomSheetContent>
    </BottomSheet>
  );

  it.each(["right", "left"] as const)(
    "stands at the page's %s side as tall as the page, without a handle",
    async (side) => {
      render(at(side));
      await screen.findByText(`at the ${side}`);
      expect(document.querySelector('[data-slot="drawer-handle"]')).toBeNull();
      const css = await cssOf(classesOf(drawer()));
      // its height the page's, no more than a little over half of its width
      expect(css).toMatch(/height: 100%;/);
      expect(css).toMatch(/width: clamp\(20rem, ?calc\(25rem ?\+ ?var\(--sheet-out\)\), ?55%\);/);
      // it comes from its side, and only what the glass keeps at that side is kept there
      expect(css).toContain(`translateX(${side === "right" ? "" : "-"}100%)`);
      expect(css).toContain(`--sheet-${side}: var(--sheet-out);`);
      expect(css).toContain(`--sheet-${side === "right" ? "left" : "right"}: 0px;`);
      // a finger's way across is the sheet's, not the browser's
      expect(css).toMatch(/touch-action: var\(--pan-down\);/);
    },
  );

  it("is drawn anew at another side while it is open, and stands there at once", async () => {
    const { rerender } = render(at("bottom"));
    await screen.findByText("at the bottom");
    await waitFor(() => {
      expect(drawer().classList.contains("transition-none")).toBe(false);
    });
    rerender(at("right"));
    expect(screen.getByText("at the right")).toBeTruthy();
    expect(drawer().classList.contains("transition-none")).toBe(true);
    rerender(at("bottom"));
    expect(screen.getByText("at the bottom")).toBeTruthy();
    expect(document.querySelector('[data-slot="drawer-handle"]')).not.toBeNull();
  });

  /** A finger from one place to another over `ms`; how far the sheet was moved at the end, before it was let go. */
  const drag = async (el: Element, by: readonly [number, number], ms = 400) => {
    const says = (type: string, x: number, y: number, timeStamp: number) => {
      const e = new PointerEvent(type, { bubbles: true, pointerId: 7, pointerType: "touch", clientX: x, clientY: y });
      Object.defineProperty(e, "timeStamp", { value: timeStamp });
      act(() => {
        el.dispatchEvent(e);
      });
    };
    says("pointerdown", 600, 200, 1000);
    for (let i = 1; i <= 8; i++) says("pointermove", 600 + (by[0] * i) / 8, 200 + (by[1] * i) / 8, 1000 + (ms * i) / 8);
    const moved = drawer().style.getPropertyValue("--page-drag");
    says("pointerup", 600 + by[0], 200 + by[1], 1000 + ms);
    // the click it swallows would come in the same task
    await new Promise((ok) => setTimeout(ok, 5));
    return moved;
  };

  it.each([
    ["right", 1],
    ["left", -1],
  ] as const)("at the %s follows a finger back to its side, anywhere but in a field", async (side, way) => {
    const changed: boolean[] = [];
    render(
      at(side, (o) => {
        changed.push(o);
      }),
    );
    const rows = await screen.findByText(`at the ${side}`);
    Object.defineProperty(drawer(), "offsetWidth", { value: 400 });
    // a finger down the rows scrolls them; one the other way, one a little way, and one in a field leave it where it is
    expect(await drag(rows, [way * 30, 180])).toBe("");
    expect(await drag(rows, [way * -150, 0])).toBe("0px");
    expect(await drag(rows, [way * 60, 4], 1000)).toBe(`${String(way * 60)}px`);
    expect(drawer().style.getPropertyValue("--page-drag")).toBe("");
    expect(await drag(screen.getByLabelText("Name"), [way * 160, 0])).toBe("");
    expect(changed).toEqual([]);
    // a quarter of it, slowly; and a flick
    await drag(rows, [way * 130, 10], 2000);
    expect(changed).toEqual([false]);
    await drag(screen.getByText("My 6220"), [way * 50, 0], 60);
    expect(changed).toEqual([false, false]);
  });

  it("is a menu's action sheet under a finger: its title drawn, its rows, Cancel closing it", async () => {
    render(
      <LayoutProvider layout={FINGER}>
        <Menu>
          <MenuTrigger>
            <button type="button">More</button>
          </MenuTrigger>
          <MenuContent title="Phone">
            <MenuItem>Rename</MenuItem>
          </MenuContent>
        </Menu>
      </LayoutProvider>,
    );
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: "More" }));
    });
    await waitFor(() => {
      expect(document.querySelector('[data-slot="menu-sheet"]')).not.toBeNull();
    });
    expect(document.querySelector('[data-slot="drawer-handle"]')).toBeNull();
    expect(screen.getByText("Phone")).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Rename" })).toBeTruthy();
    expect(openOverlays().map((o) => o.kind)).toContain("menu");
    const cancel = document.querySelector('[data-slot="menu-sheet-cancel"]');
    if (!cancel) throw new Error("no Cancel");
    act(() => {
      fireEvent.click(cancel);
    });
    await waitFor(() => {
      expect(document.querySelector('[data-slot="menu-sheet"]')).toBeNull();
    });
  });
});
