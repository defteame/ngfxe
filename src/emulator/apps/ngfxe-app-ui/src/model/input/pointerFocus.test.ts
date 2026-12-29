// SPDX-License-Identifier: MPL-2.0
// Which clicks hand the keyboard to the phone (`./pointerFocus.ts`).

import { afterEach, describe, expect, it } from "vitest";

import { doneWith } from "./pointerFocus";

afterEach(() => {
  document.body.innerHTML = "";
});

/** Whether a click on the element marked `x` does. */
function click(html: string, detail = 1): boolean {
  document.body.innerHTML = html;
  return doneWith({ detail, target: document.querySelector("#x") }) !== null;
}

describe("the keyboard after a click", () => {
  it("goes to the phone from a control that is done with, wherever on it the pointer was", () => {
    expect(click('<button id="x">Charger</button>')).toBe(true);
    expect(click('<button><svg id="x"></svg></button>')).toBe(true);
    expect(click('<button role="switch" id="x"></button>')).toBe(true);
    expect(click('<input type="checkbox" id="x">')).toBe(true);
    expect(click('<a href="#guide" id="x">Guide</a>')).toBe(true);
    expect(click("<details><summary id=x>More</summary></details>")).toBe(true);
  });

  it("stays with a control the keyboard worked", () => {
    expect(click('<button id="x">Charger</button>', 0)).toBe(false);
  });

  it("stays where it is of use: a field, a slider, a menu's title, a row the arrows walk, a window, the phone", () => {
    expect(click('<input id="x">')).toBe(false);
    expect(click('<input type="range" id="x">')).toBe(false);
    expect(click('<button aria-haspopup="menu" id="x">View</button>')).toBe(false);
    expect(click('<button data-row="" id="x">Photo</button>')).toBe(false);
    expect(click('<div data-files="folder"><button id="x">Back to Gallery</button></div>')).toBe(false);
    expect(click('<div role="dialog"><button id="x">Call</button></div>')).toBe(false);
    expect(click('<div data-phone-keys><button id="x">5</button></div>')).toBe(false);
  });

  it("stays as it is after a click on plain ground", () => {
    expect(click('<p id="x">Words to select</p>')).toBe(false);
    expect(doneWith({ detail: 1, target: null })).toBeNull();
  });
});
