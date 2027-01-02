// SPDX-License-Identifier: MPL-2.0
// A press belongs to the control it went down on, also where the window takes another size under it; and everything
// else stays the browser's.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keepPresses } from "./moved-press";

/** A form's buttons in a window 400 wide: where each stands, and what was pressed. */
let acted: string[];
let heard: string[];
let stop: () => void;

function put(name: string, top: number, into: Element = document.body, tag = "button"): HTMLElement {
  const el = document.createElement(tag);
  el.id = name;
  el.addEventListener("click", () => {
    acted.push(name);
  });
  into.append(el);
  stand(el, top);
  return el;
}

/** The control's box: 100 wide and 40 high, its top at `top`. */
function stand(el: Element, top: number): void {
  vi.spyOn(el, "getBoundingClientRect").mockReturnValue(new DOMRect(20, top, 100, 40));
}

const height = (h: number) => {
  vi.stubGlobal("innerHeight", h);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(h);
};

const at = (y: number, more: PointerEventInit = {}): PointerEventInit => ({
  bubbles: true,
  cancelable: true,
  composed: true,
  isPrimary: true,
  pointerType: "touch",
  detail: 1,
  clientX: 70,
  clientY: y,
  ...more,
});
const down = (el: Element, y: number, more?: PointerEventInit) =>
  el.dispatchEvent(new PointerEvent("pointerdown", at(y, more)));
const up = (el: Element, y: number, more?: PointerEventInit) =>
  el.dispatchEvent(new PointerEvent("pointerup", at(y, more)));
/** The browser's click, on what lies under the pointer as it lifts. */
const click = (el: Element, y: number, more?: PointerEventInit) =>
  el.dispatchEvent(new PointerEvent("click", at(y, more)));

beforeEach(() => {
  acted = [];
  heard = [];
  height(888);
  stop = keepPresses("[data-key]");
  document.body.onclick = (e) => {
    heard.push((e.target as Element).id || "page");
  };
});

afterEach(() => {
  stop();
  document.body.onclick = null;
  document.body.innerHTML = "";
  vi.unstubAllGlobals();
});

describe("a press as the keyboard comes or goes", () => {
  it("counts for the button it went down on, not for what has come under the finger", () => {
    const save = put("save", 518);
    const remove = put("delete", 634);
    down(save, 530);
    height(580);
    stand(save, 402);
    stand(remove, 518);
    click(remove, 530);
    expect(acted).toEqual(["save"]);
    // one click in all, and it is the button's
    expect(heard).toEqual(["save"]);
  });

  it("lets nothing else see the tap's mouse: a tab that came under the finger stays as it is", () => {
    const save = put("save", 402);
    const tab = put("tab", 300);
    const seen: string[] = [];
    for (const t of ["mousedown", "mouseup"]) {
      tab.addEventListener(t, () => {
        seen.push(t);
      });
    }
    height(580);
    down(save, 420);
    height(888);
    stand(save, 519);
    stand(tab, 400);
    const mouse = (type: string) =>
      tab.dispatchEvent(
        new MouseEvent(type, { bubbles: true, cancelable: true, detail: 1, clientX: 70, clientY: 420 }),
      );
    expect([mouse("mousedown"), mouse("mouseup")]).toEqual([false, false]);
    click(tab, 420);
    expect(seen).toEqual([]);
    expect(acted).toEqual(["save"]);
    expect(document.activeElement).toBe(save);
  });

  it("counts also where the page moves the button only a while after the window's new size", () => {
    const save = put("save", 518);
    height(580);
    window.dispatchEvent(new Event("resize"));
    down(save, 530);
    stand(save, 402);
    click(document.body, 530);
    expect(acted).toEqual(["save"]);
    expect(heard).toEqual(["save"]);
  });

  // Android 10 doesn't name the kind of every pointer
  it.each(["touch", ""])(
    "counts also where the page scrolls back to the field once a finger has lifted (%j)",
    (kind) => {
      const save = put("save", 66);
      down(save, 88, { pointerType: kind });
      up(save, 88, { pointerType: kind });
      stand(save, 193);
      click(document.body, 88, { pointerType: kind });
      expect(acted).toEqual(["save"]);
      expect(heard).toEqual(["save"]);
    },
  );

  it("counts for the mouse too, whose click then comes to what holds both", () => {
    height(580);
    const save = put("save", 402);
    down(save, 420, { pointerType: "mouse" });
    height(888);
    stand(save, 519);
    click(document.body, 420, { pointerType: "mouse" });
    expect(acted).toEqual(["save"]);
    expect(heard).toEqual(["save"]);
  });

  it("counts for a button pressed on its icon, and sends its form", () => {
    const form = document.createElement("form");
    const sent = vi.fn((e: Event) => {
      e.preventDefault();
    });
    form.addEventListener("submit", sent);
    document.body.append(form);
    const save = put("save", 518, form);
    (save as HTMLButtonElement).type = "submit";
    const icon = document.createElement("i");
    save.append(icon);
    down(icon, 530);
    height(580);
    stand(save, 402);
    click(form, 530);
    expect(sent).toHaveBeenCalledTimes(1);
  });

  it("counts once where the button is still under the finger", () => {
    const save = put("save", 518);
    down(save, 530);
    height(580);
    stand(save, 500);
    click(save, 530);
    expect(acted).toEqual(["save"]);
  });
});

describe("everything else stays the browser's", () => {
  /** The save button pressed and the window made smaller, the click elsewhere. */
  const moved = (pressed: HTMLElement, y = 530, more?: PointerEventInit) => {
    down(pressed, 530);
    height(580);
    stand(pressed, 402);
    click(document.body, y, more);
  };

  it("a finger that slides off a button gives the press up", () => {
    moved(put("save", 518), 560);
    expect(acted).toEqual([]);
    expect(heard).toEqual(["page"]);
  });

  it("one that lifts beside the button too, whatever moves then", () => {
    const save = put("save", 518);
    down(save, 530);
    up(document.body, 570);
    stand(save, 402);
    click(document.body, 570);
    expect(acted).toEqual([]);
  });

  it("the mouse let go beside a button that stands where it stood gives it up too", () => {
    const save = put("save", 518);
    down(save, 556, { pointerType: "mouse" });
    click(document.body, 561, { pointerType: "mouse" });
    expect(acted).toEqual([]);
  });

  it("a list that scrolls under the pointer presses nothing", () => {
    const row = put("row", 518);
    down(row, 530, { pointerType: "mouse" });
    stand(row, 402);
    click(document.body, 530, { pointerType: "mouse" });
    expect(acted).toEqual([]);
  });

  it("so does one that scrolls before the finger lifts", () => {
    const row = put("row", 518);
    down(row, 530);
    stand(row, 402);
    up(document.body, 530);
    click(document.body, 530);
    expect(acted).toEqual([]);
  });

  it("so does one that scrolls long after the keyboard came", () => {
    const now = vi.spyOn(performance, "now").mockReturnValue(0);
    const row = put("row", 518);
    height(580);
    window.dispatchEvent(new Event("resize"));
    now.mockReturnValue(1500);
    down(row, 530);
    stand(row, 402);
    click(document.body, 530);
    now.mockRestore();
    expect(acted).toEqual([]);
  });

  it("a finger the browser takes for a scroll presses nothing, whatever the window does", () => {
    const row = put("row", 518);
    down(row, 530);
    row.dispatchEvent(new PointerEvent("pointercancel", at(530)));
    height(580);
    stand(row, 402);
    click(document.body, 530);
    expect(acted).toEqual([]);
  });

  it("a phone's key is left alone: it acted as the finger came down", () => {
    const key = put("key", 518, document.body, "div");
    key.setAttribute("role", "button");
    key.dataset.key = "5";
    moved(key);
    expect(acted).toEqual([]);
    expect(heard).toEqual(["page"]);
  });

  it("a button gone or switched off meanwhile does nothing", () => {
    const gone = put("gone", 518);
    down(gone, 530);
    gone.remove();
    height(580);
    click(document.body, 530);
    const off = put("off", 518);
    height(888);
    down(off, 530);
    (off as HTMLButtonElement).disabled = true;
    height(580);
    stand(off, 402);
    click(document.body, 530);
    expect(acted).toEqual([]);
  });

  it("the keyboard's click is its own control's", () => {
    const save = put("save", 518);
    const other = put("other", 634);
    down(save, 530);
    height(580);
    stand(save, 402);
    click(other, 0, { detail: 0, pointerType: "" });
    expect(acted).toEqual(["other"]);
  });
});
