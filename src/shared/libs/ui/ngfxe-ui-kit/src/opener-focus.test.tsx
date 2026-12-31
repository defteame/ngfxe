// SPDX-License-Identifier: MPL-2.0
// A dialog a menu's row opened gives the keyboard back to the menu's button, the row being gone with its menu; where the
// button is gone too, to the first control of its card; where the menu was gone before the dialog opened, still to its
// button; for a menu in a sheet, named by its own title, to the button that controls the sheet; and where the menu's
// page says the keyboard goes elsewhere, there. A dialog a pointer opened gives it where the page takes it, if it does.

import { act, cleanup, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { useMenuGives, useOpenerFocus, usePointerBack } from "./opener-focus";
import { overlayRef } from "./overlay";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

/** A card in a list: its Start, its menu's button. */
function card(): { button: HTMLButtonElement } {
  const list = document.createElement("ul");
  const item = document.createElement("li");
  const start = document.createElement("button");
  start.textContent = "Start";
  const button = document.createElement("button");
  button.id = "actions";
  button.textContent = "Actions";
  item.append(start, button);
  list.append(item);
  document.body.append(list);
  return { button };
}

/** The card's menu, named by its button, its row with the keyboard. */
function menu(): HTMLElement {
  const m = document.createElement("div");
  m.setAttribute("role", "menu");
  m.setAttribute("aria-labelledby", "actions");
  const row = document.createElement("div");
  row.setAttribute("role", "menuitem");
  row.tabIndex = -1;
  m.append(row);
  document.body.append(m);
  act(() => {
    row.focus();
  });
  return m;
}

/** The dialog closed through `giveBack`: whether Radix's own focus was set aside. */
function close(giveBack: (e: Event) => void): boolean {
  const e = new Event("focusOutsideUnmount", { cancelable: true });
  act(() => {
    giveBack(e);
  });
  return e.defaultPrevented;
}

const focused = () => document.activeElement?.textContent;

describe("the keyboard given back to a menu's opener", () => {
  it("is the menu's button, the row gone with its menu", () => {
    card();
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    const m = menu();
    h.rerender({ open: true });
    m.remove();
    expect(close(h.result.current)).toBe(true);
    expect(focused()).toBe("Actions");
  });

  it("is the card's first control where the button is gone too", () => {
    const { button } = card();
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    const m = menu();
    h.rerender({ open: true });
    m.remove();
    button.remove();
    expect(close(h.result.current)).toBe(true);
    expect(focused()).toBe("Start");
  });

  it("is the button that controls a menu's sheet, the menu named by its title (a phone-shaped window's)", () => {
    const button = document.createElement("button");
    button.textContent = "Settings";
    button.setAttribute("aria-controls", "sheet");
    document.body.append(button);
    // the sheet, its menu named by its title, the keyboard on its row as the dialog opens (its own opened at once)
    const sheet = document.createElement("div");
    sheet.id = "sheet";
    sheet.setAttribute("role", "dialog");
    const m = document.createElement("div");
    m.setAttribute("role", "menu");
    m.setAttribute("aria-label", "Settings");
    const row = document.createElement("div");
    row.setAttribute("role", "menuitem");
    row.tabIndex = -1;
    m.append(row);
    sheet.append(m);
    document.body.append(sheet);
    act(() => {
      row.focus();
    });
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    h.rerender({ open: true });
    sheet.remove();
    expect(close(h.result.current)).toBe(true);
    expect(focused()).toBe("Settings");
  });

  it("is where the menu's page gives it as the menu closes, by what the page says then; else the menu's button", () => {
    card();
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    const phone = document.createElement("button");
    phone.textContent = "Phone";
    document.body.append(phone);
    let byPointer = true;
    const says = renderHook(() =>
      useMenuGives((e) => {
        if (!byPointer) return;
        e.preventDefault();
        phone.focus();
      }),
    );
    for (const to of ["Phone", "Actions"]) {
      const m = menu();
      says.result.current(m);
      h.rerender({ open: true });
      m.remove();
      expect(close(h.result.current)).toBe(true);
      expect(focused()).toBe(to);
      h.rerender({ open: false });
      byPointer = false;
    }
  });

  it("is the menu's button where the menu was gone as the dialog opened", () => {
    card();
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    menu().remove();
    expect(document.activeElement).toBe(document.body);
    h.rerender({ open: true });
    expect(close(h.result.current)).toBe(true);
    expect(focused()).toBe("Actions");
  });
});

describe("the keyboard after a question over another window", () => {
  it("is in that window: on the opener, or on the window where the opener is off or gone", () => {
    const phone = document.createElement("button");
    phone.textContent = "Phone";
    const under = document.createElement("div");
    under.tabIndex = -1;
    const ask = document.createElement("button");
    ask.textContent = "Remove";
    under.append(ask);
    document.body.append(phone, under);
    const ref = overlayRef<HTMLElement>("dialog");
    // a page that takes the keyboard after what a pointer opened: not from a window still open
    renderHook(() => {
      usePointerBack(() => {
        phone.focus();
        return true;
      });
    });
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    const after = (meanwhile: () => void) => {
      ask.focus();
      fireEvent.pointerDown(ask);
      h.rerender({ open: true });
      ask.blur();
      meanwhile();
      expect(close(h.result.current)).toBe(true);
      h.rerender({ open: false });
      return document.activeElement;
    };
    ref(under);
    expect(after(() => undefined)).toBe(ask);
    expect(after(() => (ask.disabled = true))).toBe(under);
    ask.disabled = false;
    expect(
      after(() => {
        ask.remove();
      }),
    ).toBe(under);
    // the window on its way out too: as without it
    under.append(ask);
    expect(after(() => (under.dataset.state = "closed"))).toBe(phone);
    ref(null);
  });
});

describe("the keyboard after a dialog that a pointer opened", () => {
  it("goes where the page takes it, else to the opener; after one a key opened, to the opener", () => {
    const { button } = card();
    const phone = document.createElement("button");
    phone.textContent = "Phone";
    document.body.append(phone);
    const from: (string | null | undefined)[] = [];
    let takes = true;
    const page = renderHook(() => {
      usePointerBack((el) => {
        from.push(el?.textContent);
        if (takes) phone.focus();
        return takes;
      });
    });
    const h = renderHook(({ open }) => useOpenerFocus(open), { initialProps: { open: false } });
    /** The dialog opened from the button and closed: who has the keyboard then. */
    const after = (by: "pointer" | "key") => {
      button.focus();
      if (by === "pointer") fireEvent.pointerDown(button);
      else fireEvent.keyDown(button, { key: "Enter" });
      h.rerender({ open: true });
      // closed by the other hand
      if (by === "key") fireEvent.pointerDown(phone);
      else fireEvent.keyDown(phone, { key: "Escape" });
      button.blur();
      expect(close(h.result.current)).toBe(true);
      h.rerender({ open: false });
      return focused();
    };
    expect(after("pointer")).toBe("Phone");
    expect(after("key")).toBe("Actions");
    takes = false;
    expect(after("pointer")).toBe("Actions");
    expect(from).toEqual(["Actions", "Actions"]);
    // the page gone, and its say with it
    takes = true;
    page.unmount();
    expect(after("pointer")).toBe("Actions");
  });
});
