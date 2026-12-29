// SPDX-License-Identifier: MPL-2.0
// The one bottom sheet: a panel (its handle, its name said) and a menu's action sheet under a finger (its title drawn,
// its rows, Cancel apart) are the same sheet — each an overlay open while drawn (a drawer, a menu), Cancel closing the
// action sheet.

import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { classesOf, cssOf } from "../components/css-test-utils";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "../components/menu";
import { LayoutProvider } from "../layout";
import { openOverlays } from "../overlay";
import { BottomSheet, BottomSheetContent } from "./bottom-sheet";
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
