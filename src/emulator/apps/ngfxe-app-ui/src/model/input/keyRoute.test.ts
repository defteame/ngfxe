// SPDX-License-Identifier: MPL-2.0
// Where a key-down goes, by where the keyboard is (`./keyRoute.ts`).

import { afterEach, describe, expect, it } from "vitest";

import { isModifier, isTextEntry, routeFor } from "./keyRoute";

afterEach(() => {
  document.body.innerHTML = "";
});

function el(html: string): HTMLElement {
  document.body.insertAdjacentHTML("beforeend", html);
  return document.body.lastElementChild as HTMLElement;
}

describe("the key's route", () => {
  it("goes to the phone from the page's body and the phone's stage", () => {
    expect(routeFor(document.body)).toBe("phone");
    expect(routeFor(null)).toBe("phone");
    const stage = el('<div data-phone-keys tabindex="0"><button id="k">5</button></div>');
    expect(routeFor(stage)).toBe("phone");
    expect(routeFor(stage.querySelector("#k"))).toBe("phone");
  });

  it("asks only the shortcuts while a control has the keyboard", () => {
    expect(routeFor(el("<button>Refresh</button>"))).toBe("shortcuts");
    expect(routeFor(el('<input type="checkbox">'))).toBe("shortcuts");
    expect(routeFor(el('<div role="menubar"><button role="menuitem">View</button></div>').firstElementChild)).toBe(
      "shortcuts",
    );
  });

  it("gives typing to text fields, open menus and dialogs", () => {
    expect(routeFor(el("<input>"))).toBe("none");
    expect(routeFor(el('<input type="number">'))).toBe("none");
    expect(routeFor(el("<textarea></textarea>"))).toBe("none");
    expect(routeFor(el("<select><option>a</option></select>"))).toBe("none");
    expect(
      routeFor(el('<div role="menu"><div role="menuitem" tabindex="-1">Pause</div></div>').firstElementChild),
    ).toBe("none");
    expect(routeFor(el('<div role="dialog"><button>Close</button></div>').firstElementChild)).toBe("none");
    expect(routeFor(el('<div role="alertdialog"><button>Reset it</button></div>').firstElementChild)).toBe("none");
    const editable = el('<div contenteditable="true">x</div>');
    expect(isTextEntry(editable) || editable.contentEditable === "true").toBe(true);
  });

  it("knows the modifier keys", () => {
    expect(["ShiftLeft", "ControlRight", "AltLeft", "MetaRight"].every(isModifier)).toBe(true);
    expect(["KeyS", "Shift", "Control", "Space"].some(isModifier)).toBe(false);
  });
});
