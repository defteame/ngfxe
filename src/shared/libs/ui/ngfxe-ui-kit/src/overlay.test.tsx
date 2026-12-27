// SPDX-License-Identifier: MPL-2.0
// The open overlays: a kit dialog and menu register while drawn and unregister with them, in opening order; an element
// in one is known; the page is busy while one is open or a field has the keyboard; an overlay's own ref gets its
// element too; each keeps toasts clear of it while open.

import { cleanup, render } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Dialog, DialogContent, DialogDescription, DialogTitle } from "./components/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./components/dropdown-menu";
import { inOverlay, onOverlays, openOverlays, overlayOpen, overlayRef, pageBusy } from "./overlay";
import { toastClearBoxes } from "./toast-clear";

afterEach(cleanup);

function Page({ dialog, menu }: { dialog: boolean; menu: boolean }) {
  return (
    <>
      <input aria-label="Name" />
      <Dialog open={dialog}>
        <DialogContent>
          <DialogTitle>Rename</DialogTitle>
          <DialogDescription>A new name</DialogDescription>
        </DialogContent>
      </Dialog>
      <DropdownMenu open={menu} modal={false}>
        <DropdownMenuTrigger>More</DropdownMenuTrigger>
        <DropdownMenuContent>
          <DropdownMenuItem>Rename</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </>
  );
}

describe("the overlays open", () => {
  it("are the kit's dialogs and menus while drawn, in the order they opened", () => {
    const { rerender } = render(<Page dialog={false} menu={false} />);
    expect(overlayOpen()).toBe(false);
    rerender(<Page dialog={false} menu />);
    rerender(<Page dialog menu />);
    expect(openOverlays().map((o) => o.kind)).toEqual(["menu", "dialog"]);
    expect(overlayOpen(["menu"])).toBe(true);
    expect(overlayOpen(["menu", "dialog"])).toBe(false);
    const item = document.querySelector('[role="menuitem"]');
    expect(inOverlay(item)).toBe(true);
    expect(inOverlay(item, ["dialog"])).toBe(false);
    expect(inOverlay(document.body)).toBe(false);
    rerender(<Page dialog={false} menu={false} />);
    expect(overlayOpen()).toBe(false);
  });

  it("know what opened over them while drawn, and since they closed: never themselves while drawn again", () => {
    const sheet = overlayRef<HTMLElement>("menu");
    const window = overlayRef<HTMLElement>("dialog");
    const under = overlayRef<HTMLElement>("dialog");
    const el = () => document.createElement("div");
    under(el());
    for (let times = 0; times < 2; times += 1) {
      sheet(el());
      expect(sheet.openedOver()).toBe(false);
      window(el());
      expect(sheet.openedOver()).toBe(true);
      expect(window.openedOver()).toBe(false);
      sheet(null);
      expect([sheet.openedOver(), sheet.openedSinceClose()]).toEqual([true, true]);
      window(null);
      expect([sheet.openedOver(), sheet.openedSinceClose()]).toEqual([false, false]);
    }
    under(null);
  });

  it("tell their readers as they come and go", () => {
    const f = vi.fn();
    const off = onOverlays(f);
    const { rerender } = render(<Page dialog={false} menu={false} />);
    rerender(<Page dialog menu={false} />);
    expect(f).toHaveBeenCalled();
    off();
    f.mockClear();
    rerender(<Page dialog={false} menu={false} />);
    expect(f).not.toHaveBeenCalled();
  });

  it("make the page busy, as a field with the keyboard does", () => {
    const { rerender } = render(<Page dialog={false} menu={false} />);
    expect(pageBusy()).toBe(false);
    document.querySelector<HTMLInputElement>("input")?.focus();
    expect(pageBusy()).toBe(true);
    document.querySelector<HTMLInputElement>("input")?.blur();
    rerender(<Page dialog menu={false} />);
    expect(pageBusy()).toBe(true);
  });

  it("give the ref they were given their element, and take it back", () => {
    const given = createRef<HTMLDivElement>();
    const ref = overlayRef("dialog", given);
    const el = document.createElement("div");
    const gone = ref(el);
    expect(given.current).toBe(el);
    expect(inOverlay(el)).toBe(true);
    if (typeof gone === "function") gone();
    expect(given.current).toBe(null);
    expect(inOverlay(el)).toBe(false);
  });

  it("keep toasts clear of each: a menu's place and its title, a modal's content", () => {
    const { rerender } = render(<Page dialog={false} menu />);
    // the menu's place and its title's
    expect(toastClearBoxes()).toHaveLength(2);
    const menu = document.querySelector('[role="menu"]');
    expect(menu?.parentElement?.hasAttribute("data-toast-clear")).toBe(true);
    expect(menu?.getAttribute("aria-labelledby")).toBe(document.querySelector("button")?.id);
    rerender(<Page dialog menu={false} />);
    expect(toastClearBoxes()).toHaveLength(1);
    expect(document.querySelector('[role="dialog"]')?.hasAttribute("data-toast-clear")).toBe(true);
    const drawer = overlayRef("drawer")(document.createElement("div"));
    expect(toastClearBoxes()).toHaveLength(2);
    if (typeof drawer === "function") drawer();
    rerender(<Page dialog={false} menu={false} />);
    expect(toastClearBoxes()).toEqual([]);
  });
});
