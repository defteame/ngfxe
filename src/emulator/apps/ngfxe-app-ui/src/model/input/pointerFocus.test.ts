// SPDX-License-Identifier: MPL-2.0
// Which clicks hand the keyboard to the phone (`./pointerFocus.ts`).

import { afterEach, describe, expect, it, vi } from "vitest";

import { doneWith, leftWith, pressedOff } from "./pointerFocus";

afterEach(() => {
  document.getSelection()?.removeAllRanges();
  document.body.innerHTML = "";
});

/** Whether a click on the element marked `x` does; `had`: what had the keyboard as the click came. */
function click(html: string, detail = 1, had?: string): boolean {
  document.body.innerHTML = html;
  const from = had === undefined ? null : document.querySelector(had);
  return doneWith({ detail, target: document.querySelector("#x") }, from).length > 0;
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
    expect(doneWith({ detail: 1, target: null })).toEqual([]);
  });

  it("goes to the phone from the ground of the menu's panel, which a browser gives it to for a click there", () => {
    const panel = (inside: string) => `<div data-section-body="actions" tabindex="-1">${inside}</div>`;
    const ground = "[data-section-body]";
    expect(click(panel('<h3 id="x">Power</h3>'), 1, ground)).toBe(true);
    // a button that a browser gives no focus: the ground has it all the same
    click(panel('<button id="x">Charger</button>'));
    const [button, body] = [document.querySelector("#x"), document.querySelector(ground)];
    expect(doneWith({ detail: 1, target: button }, body)).toEqual([button, body]);
    // the ground had it for no click of its own (its section was asked for), or a key's
    expect(doneWith({ detail: 1, target: button }, button)).toEqual([button]);
    expect(click(panel('<h3 id="x">Power</h3>'), 0, ground)).toBe(false);
    // in a window over the phone, and where a control in it keeps the keyboard
    expect(click(`<div role="dialog">${panel('<h3 id="x">Power</h3>')}</div>`, 1, ground)).toBe(false);
    expect(click(panel('<button data-row="" id="x">Photo</button>'), 1, ground)).toBe(false);
  });

  it("goes to the phone from a group the arrow keys walk, for a click between two of its controls", () => {
    const group = (role: string, inside = "") => `<div role="${role}" tabindex="0" id="x">${inside}</div>`;
    for (const role of ["radiogroup", "tablist", "menubar"]) {
      const had = `[role="${role}"]`;
      expect(click(group(role), 1, had)).toBe(true);
      // the group did not have it, or a window has the group
      expect(click(group(role), 1)).toBe(false);
      expect(click(`<div role="dialog">${group(role)}</div>`, 1, had)).toBe(false);
      // a control that is off sends no click
      document.body.innerHTML = group(role, "<button disabled></button>");
      expect(pressedOff(document.querySelector("button"), document.querySelector(had))).toBe(true);
    }
  });

  it("goes to the phone from the ground a press on a control that is off gave it to, no click following", () => {
    const at = (html: string) => {
      document.body.innerHTML = html;
      return pressedOff(document.querySelector("#x"), document.querySelector("[data-section-body]"));
    };
    const panel = (inside: string) => `<div data-section-body="actions" tabindex="-1">${inside}</div>`;
    expect(at(panel('<button disabled><svg id="x"></svg></button>'))).toBe(true);
    expect(at(panel('<select disabled id="x"></select>'))).toBe(true);
    // the click of one that is on, or of the ground, hands it on itself
    expect(at(panel('<button id="x">Charger</button>'))).toBe(false);
    expect(at(panel('<h3 id="x">Power</h3>'))).toBe(false);
    // pressed elsewhere, and the section asked for since; and in a window over the phone
    expect(at(`<button disabled id="x"></button>${panel("")}`)).toBe(false);
    expect(at(`<div role="dialog">${panel('<button disabled id="x"></button>')}</div>`)).toBe(false);
  });

  it("goes to the phone from there where the page was told of no press: the control that is off is under the pointer", () => {
    const of = (html: string) => {
      document.body.innerHTML = html;
      const body = document.querySelector("[data-section-body]");
      if (body === null) throw new Error("no section");
      return body;
    };
    /** The pointer over `x`, which this page's engine doesn't know. */
    const over = (body: Element) => {
      const x = document.querySelector("#x");
      vi.spyOn(body, "querySelector").mockImplementation((s) =>
        s.endsWith(":hover") && x?.matches(s.slice(0, -":hover".length)) ? x : null,
      );
      return body;
    };
    const panel = (inside: string) => `<div data-section-body="actions" tabindex="-1">${inside}</div>`;
    expect(pressedOff(null, of(panel('<button disabled id="x">Headset</button>')))).toBe(false);
    expect(pressedOff(null, over(of(panel('<button disabled id="x">Headset</button>'))))).toBe(true);
    // the press the page was last told of was another's
    const body = over(of(`${panel('<button disabled id="x">Headset</button>')}<button id="y"></button>`));
    expect(pressedOff(document.querySelector("#y"), body)).toBe(true);
    expect(pressedOff(null, over(of(panel('<button id="x">Charger</button>'))))).toBe(false);
    expect(pressedOff(null, over(of(`<div role="dialog">${panel('<button disabled id="x"></button>')}</div>`)))).toBe(
      false,
    );
  });

  it("goes to the phone from a control the click took off the page, not from one that stays elsewhere", () => {
    document.body.innerHTML = '<button id="x">Keyboard map</button><input id="y">';
    const [button, field] = [document.querySelector("#x"), document.querySelector("#y")];
    if (button === null) throw new Error("no button");
    expect(leftWith([button], button)).toBe(true);
    // its click moved the keyboard itself, or it never had it
    expect(leftWith([button], field)).toBe(false);
    expect(leftWith([button], document.body)).toBe(false);
    button.remove();
    expect(leftWith([button], document.body)).toBe(true);
    expect(leftWith([button], null)).toBe(true);
    expect(leftWith([button], field)).toBe(false);
  });

  it("stays with words selected in the panel, for the key that copies them", () => {
    document.body.innerHTML = '<div data-section-body="log" tabindex="-1"><p id="x">Words to select</p></div>';
    const words = document.querySelector("#x");
    const body = document.querySelector("[data-section-body]");
    if (words === null) throw new Error("no words");
    document.getSelection()?.selectAllChildren(words);
    expect(doneWith({ detail: 1, target: words }, body)).toEqual([]);
    document.getSelection()?.removeAllRanges();
    expect(doneWith({ detail: 1, target: words }, body)).toEqual([body]);
  });
});
