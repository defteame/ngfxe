// SPDX-License-Identifier: MPL-2.0
// Where a window of the running phone leaves the keyboard: on the phone; with the menu's sheet over the phone, on the
// row that opened the window, or on the section shown where that row is gone.

import { afterEach, describe, expect, it } from "vitest";

import { focusBack } from "./focusBack";

afterEach(() => {
  document.body.replaceChildren();
});

/** The page: the phone, and the menu with one row, docked beside it or in a sheet over it. */
function page(sheet: boolean): { row: HTMLElement } {
  const menu = `<div data-menu><div data-section-body="actions" tabindex="-1"><button>Synchronisation…</button></div></div>`;
  document.body.innerHTML = `<div data-phone-keys tabindex="0"></div>${sheet ? `<div role="dialog">${menu}</div>` : menu}`;
  const row = document.querySelector("button");
  if (row === null) throw new Error("no row");
  return { row };
}

describe("the keyboard after a window of the phone", () => {
  it("is on the phone where the menu stands beside it", () => {
    const { row } = page(false);
    focusBack(row);
    expect(document.activeElement?.hasAttribute("data-phone-keys")).toBe(true);
  });

  it("is on the row in the sheet over the phone, or on its section where the row is gone", () => {
    const { row } = page(true);
    focusBack(row);
    expect(document.activeElement).toBe(row);
    row.remove();
    focusBack(row);
    expect(document.activeElement?.getAttribute("data-section-body")).toBe("actions");
  });
});
