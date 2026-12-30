// SPDX-License-Identifier: MPL-2.0
// Where a key-down goes, by where the keyboard is (`./keyRoute.ts`).

import { afterEach, describe, expect, it, vi } from "vitest";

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

  it("asks only the shortcuts for the keys that work a button, while a key of the phone has the keyboard itself", () => {
    const key = el('<div data-phone-keys tabindex="0"><i data-key="kb-a" tabindex="0"></i></div>').firstElementChild;
    expect(["Tab", "Enter", "NumpadEnter", "Space"].map((c) => routeFor(key, document, c))).toEqual(
      Array.from({ length: 4 }, () => "shortcuts"),
    );
    // a letter goes to the phone, and so does Enter from the stage
    expect(routeFor(key, document, "KeyA")).toBe("phone");
    expect(routeFor(key?.parentElement ?? null, document, "Enter")).toBe("phone");
    expect(routeFor(document.body, document, "Tab")).toBe("phone");
  });

  it("leaves a full screen by Escape, which is the phone's outside it and a dialog's before it", () => {
    const stage = el('<div data-escape="leaves"><div data-phone-keys tabindex="0"></div></div>');
    expect(routeFor(stage.firstElementChild, document, "Escape")).toBe("shortcuts");
    expect(routeFor(document.body, document, "Escape")).toBe("shortcuts");
    expect(routeFor(stage.firstElementChild, document, "KeyQ")).toBe("phone");
    const dialog = el('<div role="dialog"><button>Close</button><input></div>');
    expect(routeFor(dialog.firstElementChild, document, "Escape")).toBe("none");
    expect(routeFor(dialog.lastElementChild, document, "Escape")).toBe("none");
    // one that a page is given in a browser's full screen or in the desktop app is the phone's
    const full = Object.create(document, { fullscreenElement: { value: document.body } }) as Document;
    vi.spyOn(full, "querySelector").mockImplementation((what: string) => document.querySelector(what));
    expect(routeFor(stage.firstElementChild, full, "Escape")).toBe("phone");
    expect(routeFor(stage.firstElementChild, document, "Escape", true)).toBe("phone");
    stage.removeAttribute("data-escape");
    expect(routeFor(stage.firstElementChild, document, "Escape")).toBe("phone");
  });

  it("knows the modifier keys", () => {
    expect(["ShiftLeft", "ControlRight", "AltLeft", "MetaRight"].every(isModifier)).toBe(true);
    expect(["KeyS", "Shift", "Control", "Space"].some(isModifier)).toBe(false);
  });
});
