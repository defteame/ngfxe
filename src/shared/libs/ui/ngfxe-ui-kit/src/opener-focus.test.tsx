// SPDX-License-Identifier: MPL-2.0
// A dialog a menu's row opened gives the keyboard back to the menu's button, the row being gone with its menu; where the
// button is gone too, to the first control of its card; and where the menu was gone before the dialog opened, still
// to its button.

import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { useOpenerFocus } from "./opener-focus";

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
