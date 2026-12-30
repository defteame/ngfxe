// SPDX-License-Identifier: MPL-2.0
// The drawn phone on every face of the presenters' contract (`@ngfxe/core/skin-cases`: the registered boards' and
// a test phone that opens): its keys, the side keys' tooltip, its lights and sound shown on the phone, and no words
// under its screen (their levels are the status bar's). And every phone's keys (`@ngfxe/core/key-faces`), each a button
// once with something on it to tell it by; and the demo communicator, open with its keyboard and closed with its cover.

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { SKIN_FACES } from "@ngfxe/core/skin-cases";
import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { communicatorOf } from "../../../core/mockDemos";
import type { Face, PhoneStatus } from "../../../core/types";
import { genericPresenter } from "../../../model/skin/genericPresenter";
import { shapePath } from "../../../model/skin/drawn";
import { emptyStatus, indicators } from "../../../model/status/status";
import { renderIn, started, testPhoneUi } from "../../../test/harness";
import { barFace, monoFace } from "../../../test/skins";
import { PhoneUiContext } from "../PhoneUi";
import { SceneView } from "../stage/SceneView";

async function drawn(face: Face, status: PhoneStatus, corner = 1, pose = Math.max(0, face.poses.length - 1)) {
  const h = await started();
  const p = genericPresenter(face, null);
  const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1, corner });
  const view = renderIn(
    h,
    <TooltipProvider>
      <PhoneUiContext value={testPhoneUi()}>
        <div data-phone-keys="">
          <SceneView presenter={p} scene={scene} status={status} />
        </div>
      </PhoneUiContext>
    </TooltipProvider>,
  );
  return { view, scene, root: view.container, h };
}

describe.each(SKIN_FACES)("the drawn phone — $name", ({ face }) => {
  it("draws each key it places once, its cap the presenter's shape, a button named for people", async () => {
    const { root, scene, view } = await drawn(face, { ...emptyStatus(), powered: true });
    const item = scene.items[0];
    if (!item) throw new Error("not laid out");
    for (const place of item.places) {
      if (!("key" in place)) continue;
      const name = face.names[place.key] ?? "";
      const keys = root.querySelectorAll(`[data-key="${CSS.escape(name)}"]`);
      expect(keys.length, name).toBe(1);
      const key = keys[0];
      expect(key?.getAttribute("role")).toBe("button");
      expect(key?.getAttribute("aria-label")).toBeTruthy();
      // the cap is the shape the pointer takes
      expect(key?.querySelector("path")?.getAttribute("d"), name).toBe(shapePath(place.shape));
    }
    view.unmount();
  });

  it("draws a theme's corners as the presenter laid them out: each cap still the shape the pointer takes", async () => {
    const { root, scene, view } = await drawn(face, { ...emptyStatus(), powered: true }, 3);
    expect(scene.corner).toBe(3);
    const item = scene.items[0];
    if (!item) throw new Error("not laid out");
    for (const place of item.places) {
      if (!("key" in place)) continue;
      const name = face.names[place.key] ?? "";
      const cap = root.querySelector(`[data-key="${CSS.escape(name)}"] path`);
      expect(cap?.getAttribute("d"), name).toBe(shapePath(place.shape));
    }
    view.unmount();
  });

  it("shows its lights on the phone, its earpiece still while it sounds, and no words under the screen", async () => {
    const off = await drawn(face, { ...emptyStatus(), powered: true });
    const phone = (r: HTMLElement) => r.querySelector<HTMLElement>("[data-key]")?.closest("svg")?.parentElement;
    const quiet = phone(off.root);
    expect(quiet?.hasAttribute("data-lit")).toBe(false);
    expect(quiet?.hasAttribute("data-vibra")).toBe(false);
    // the drawing's layers while silent: a sounding phone draws the same, nothing more at its earpiece
    const layers = quiet?.querySelectorAll(":scope > svg").length;
    expect(off.root.textContent).not.toMatch(/Light|Keys|Vibra|Sound|Phone off/);
    off.view.unmount();
    const status = {
      ...emptyStatus(),
      powered: true,
      keypad_light: 60,
      display_light: 100,
      sound: true,
      sound_hz: 1000,
      vibra: true,
      vibra_level: 3,
    };
    const on = await drawn(face, status);
    const lit = phone(on.root);
    expect(lit?.hasAttribute("data-lit")).toBe(true);
    // the keypad's 60 % of its duty as a glow shows it: the LEDs' light, sRGB-encoded (the picture's grips' curve)
    expect(lit?.style.getPropertyValue("--lit-level")).toBe("0.796");
    expect(lit?.style.getPropertyValue("--lit")).toBe("79.6%");
    // nothing at the earpiece while it sounds: the status bar's sign says it
    expect(lit?.hasAttribute("data-sound")).toBe(false);
    expect(lit?.querySelectorAll(":scope > svg").length).toBe(layers);
    // the vibra's look follows the page's motor (the running phone's, `../../../model/feel/motor.ts`), not the status
    // the face is drawn with: marked while the motor runs
    expect(lit?.hasAttribute("data-vibra")).toBe(false);
    act(() => {
      on.h.store.getState().vibra.set(true);
    });
    expect(lit?.hasAttribute("data-vibra")).toBe(true);
    expect(on.root.textContent).not.toMatch(/Light|Keys|Vibra|Sound/);
    // the vibra's and the sound's state: the status bar's two indicators
    expect(indicators(status).map((i) => [i.kind, i.lit])).toEqual([
      ["vibra", true],
      ["sound", true],
    ]);
    on.view.unmount();
  });
});

describe.each(KEY_FACES)("the drawn $title", ({ product: _, title: __, ...of }) => {
  it("has every key a person presses, once, each named and with something on it to tell it by", async () => {
    const face: Face = { ...barFace(of.lcd_w, of.lcd_h), ...of };
    const { root, view } = await drawn(face, { ...emptyStatus(), powered: true });
    const pressed = face.names.filter((name, k) => face.kinds[k] === "press" && name !== "hook");
    const keys = [...root.querySelectorAll<SVGGElement>("[data-key]")];
    expect(keys.map((k) => k.dataset.key).sort()).toEqual([...pressed].sort());
    const names = keys.map((k) => k.getAttribute("aria-label"));
    expect(new Set(names).size).toBe(keys.length);
    for (const k of keys) {
      expect(k.getAttribute("role")).toBe("button");
      const name = k.dataset.key ?? "";
      const print = k.querySelector(".print");
      // the middle of the navigation key's disc and the keys on an edge are told by where they are: an edge's by a
      // tooltip too
      const disc = root.querySelector('[data-on="arm"]') !== null;
      const plain = (k.dataset.on === "nav" && disc) || k.dataset.on === "edge";
      expect(print?.childElementCount, name).toBe(plain ? 0 : name === "*" ? 2 : 1);
    }
    view.unmount();
  });
});

describe("the drawn phone's Menu, Edit and C keys", () => {
  it("are a row over the digits, by their signs and a letter, each named for a screen reader", async () => {
    const face = barFace(176, 208, [], "1 2 3 lsk rsk up down left right send end clear edit menu".split(" "));
    const { root, view } = await drawn(face, { ...emptyStatus(), powered: true });
    const key = (name: string) => root.querySelector(`[data-key="${name}"]`);
    expect(["menu", "edit", "clear"].map((n) => key(n)?.getAttribute("aria-label"))).toEqual([
      "Menu key",
      "Edit key",
      "Clear key",
    ]);
    expect(key("clear")?.textContent).toBe("C");
    // the Menu key's sign: four squares, in lines
    expect(key("menu")?.querySelector(".chevron")?.getAttribute("d")?.match(/Z/g)).toHaveLength(4);
    expect(key("edit")?.querySelectorAll(".chevron")).toHaveLength(1);
    // a screen reader comes to them after the navigation key and before the digits
    const order = [...root.querySelectorAll<SVGGElement>("[data-key]")].map((k) => k.dataset.key);
    expect(order.slice(-7)).toEqual(["left", "edit", "menu", "clear", "1", "2", "3"]);
    view.unmount();
  });

  it("stand where their phone has them, the power key's sign with them", async () => {
    // the Nokia 2300's: C and the power key beside the navigation key
    const names = "clear send end power up down 1 2 3".split(" ");
    const beside = (side: "left" | "right") => ({ on: "beside", side, half: "upper" }) as const;
    const places = names.map((n) => (n === "clear" ? beside("left") : n === "power" ? beside("right") : null));
    const { root, view } = await drawn({ ...barFace(96, 65, [], names), places }, { ...emptyStatus(), powered: true });
    const key = (name: string) => root.querySelector<SVGGElement>(`[data-key="${name}"]`);
    expect(["clear", "power"].map((n) => key(n)?.dataset.on)).toEqual(["beside", "beside"]);
    expect(key("clear")?.textContent).toBe("C");
    expect(key("power")?.querySelectorAll(".chevron")).toHaveLength(1);
    view.unmount();
  });
});

describe("the drawn phone's navigation key without arrows", () => {
  it("is a key like the others, with a line on it, an arrow on each of the two right of it", async () => {
    const of = KEY_FACES.find((f) => f.title === "Nokia 1100");
    if (!of) throw new Error("no Nokia 1100");
    const { product: _, title: __, ...keys } = of;
    const { root, view } = await drawn(
      { ...barFace(of.lcd_w, of.lcd_h), ...keys },
      { ...emptyStatus(), powered: true },
    );
    const key = (name: string) => root.querySelector<SVGGElement>(`[data-key="${name}"]`);
    expect(root.querySelector(".disc")).toBeNull();
    expect(key("select")?.getAttribute("aria-label")).toBe("Menu");
    expect(key("select")?.querySelectorAll(".print rect")).toHaveLength(1);
    const points = (name: string) =>
      (key(name)?.querySelector(".print polyline")?.getAttribute("points") ?? "")
        .split(" ")
        .map((p) => p.split(",").map(Number));
    // the tip over its ends, and under them
    const [up, down] = [points("up"), points("down")];
    expect(up[1]?.[1]).toBeLessThan(up[0]?.[1] ?? 0);
    expect(down[1]?.[1]).toBeGreaterThan(down[0]?.[1] ?? 0);
    view.unmount();
  });
});

describe("the drawn phone from one size to the next", () => {
  it("has each thing drawn marked to ease from its own old place, for its case has a least width", async () => {
    const names = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end power volup voldown".split(" ");
    const { root, view } = await drawn(barFace(128, 128, [], names), { ...emptyStatus(), powered: true });
    const seen = [...root.querySelectorAll(".art *, .keys *")].filter((e) => e.childElementCount === 0);
    expect(seen.length).toBeGreaterThan(40);
    expect(seen.filter((e) => e.closest("[data-own-place]") === null)).toEqual([]);
    expect(root.querySelector("[data-own-place] [data-own-place]")).toBeNull();
    view.unmount();
  });
});

describe("the drawn communicator", () => {
  const cover = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right select send end power".split(" ");
  const face = communicatorOf(barFace(128, 128, [], cover));
  const [CLOSED, OPEN] = [0, 1];
  const on = { ...emptyStatus(), powered: true };
  const keysOf = (root: HTMLElement) => [...root.querySelectorAll<SVGGElement>("[data-key]")];

  it("has its keyboard and the keys beside its wide display open, each named and with something on it", async () => {
    const { root, view } = await drawn(face, on, 1, OPEN);
    const keys = keysOf(root);
    expect(keys).toHaveLength(face.poses[OPEN]?.keys.length ?? 0);
    expect(new Set(keys.map((k) => k.getAttribute("aria-label"))).size).toBe(keys.length);
    for (const k of keys) {
      expect(k.getAttribute("role")).toBe("button");
      // but on the middle of the joystick, as on a navigation key's
      const prints = k.querySelector(".print")?.childElementCount ?? 0;
      expect(prints > 0, k.dataset.key).toBe(k.dataset.key !== "kb-stick");
    }
    // the reading order: from the command buttons row by row to the last key of the last row
    expect(keys.slice(0, 5).map((k) => k.dataset.key)).toEqual(["cba1", "cba2", "cba3", "cba4", "kb-desk"]);
    expect(keys.at(-1)?.dataset.key).toBe("kb-menu");
    // the fold between its two halves, no earpiece on either; the main display in the upper
    expect(root.querySelectorAll(".fold")).toHaveLength(1);
    expect(root.querySelector(".earpiece")).toBeNull();
    expect(root.querySelector("[data-lcd]")).not.toBeNull();
    expect(root.querySelector("[data-sub-display]")).toBeNull();
    view.unmount();
  });

  it("prints the signs typed with Shift and Chr beside a key's own", async () => {
    const { root, view } = await drawn(face, on, 1, OPEN);
    const signs = (name: string) =>
      [...root.querySelectorAll(`[data-key="${name}"] .print text`)].map((t) => t.textContent);
    expect(signs("kb-9")).toEqual(["9", "(", "{"]);
    expect(signs("kb-2")).toEqual(["2", "@"]);
    expect(signs("kb-q")).toEqual(["Q"]);
    view.unmount();
  });

  it("is a phone with its cover's display and keys closed", async () => {
    const { root, view } = await drawn(face, on, 1, CLOSED);
    expect(
      keysOf(root)
        .map((k) => k.dataset.key)
        .sort(),
    ).toEqual([...cover].sort());
    expect(root.querySelector(".fold")).toBeNull();
    expect(root.querySelector(".earpiece")).not.toBeNull();
    expect(root.querySelector("[data-lcd]")).toBeNull();
    expect(root.querySelector<HTMLElement>("[data-sub-display]")?.dataset.subDisplay).toBe("cover");
    view.unmount();
  });
});

describe("the drawn phone's star key", () => {
  it("has the plus sign beside its asterisk, and key 0 its figure alone", async () => {
    const face = SKIN_FACES[0]?.face;
    if (!face) throw new Error("no face");
    const { root, view } = await drawn(face, { ...emptyStatus(), powered: true });
    const star = root.querySelector('[data-key="*"]');
    expect(star?.textContent).toBe("+");
    expect(star?.getAttribute("aria-label")).toBe("Star key");
    // its cap, its outline, and the asterisk drawn: three bars
    expect(star?.querySelectorAll("path").length).toBe(3);
    expect([...(star?.querySelectorAll("path") ?? [])].at(-1)?.getAttribute("d")?.match(/M/g)).toHaveLength(3);
    expect(root.querySelector('[data-key="0"]')?.textContent).toBe("0");
    view.unmount();
  });
});

describe("the drawn phone's keyboard focus", () => {
  it("is marked only when a Tab brought the focus to its stage: never by the stage's own focus, nor after a pointer", async () => {
    const face = SKIN_FACES[0]?.face;
    if (!face) throw new Error("no face");
    const h = await started();
    const p = genericPresenter(face, null);
    const scene = p.layout({ pose: 0, views: p.shown(0), scale: 2, dpr: 1 });
    const view = renderIn(
      h,
      <TooltipProvider>
        <PhoneUiContext value={testPhoneUi()}>
          <div tabIndex={0} data-stage="">
            <div data-phone-keys="">
              <SceneView presenter={p} scene={scene} status={{ ...emptyStatus(), powered: true }} />
            </div>
          </div>
        </PhoneUiContext>
      </TooltipProvider>,
    );
    const stage = view.container.querySelector<HTMLElement>("[data-stage]");
    const phone = view.container.querySelector("[data-drawn-body]")?.parentElement;
    if (!stage || !phone) throw new Error("not drawn");
    // the stage taking the focus itself (as when the phone starts): no mark
    act(() => {
      stage.focus();
    });
    expect(phone.hasAttribute("data-keyboard-focus")).toBe(false);
    act(() => {
      stage.blur();
    });
    // a Tab, then the focus there: marked
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
      stage.focus();
    });
    expect(phone.hasAttribute("data-keyboard-focus")).toBe(true);
    // a pointer down: gone, the focus kept
    act(() => {
      document.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    });
    expect(phone.hasAttribute("data-keyboard-focus")).toBe(false);
    expect(document.activeElement).toBe(stage);
    view.unmount();
  });
});

describe("the drawn phone's monochrome screen", () => {
  it("shows its glass round the cells as far as the phone's window, the rest of the canvas's cut off", async () => {
    const h = await started();
    const face = monoFace([], ["1", "2", "3"]);
    const p = genericPresenter(face, null);
    const scene = p.layout({ pose: 0, views: p.shown(0), scale: 3, dpr: 1, corner: 1 });
    const ui = testPhoneUi();
    const view = renderIn(
      h,
      <TooltipProvider>
        <PhoneUiContext value={ui}>
          <div data-phone-keys="">
            <SceneView presenter={p} scene={scene} status={{ ...emptyStatus(), powered: true }} />
          </div>
        </PhoneUiContext>
      </TooltipProvider>,
    );
    const box = ui.canvas.parentElement;
    expect(box?.hasAttribute("data-lcd")).toBe(true);
    // the box is the cells' (3 × 4 pixels each), the canvas 25 pixels past it: 18 of them shown above, 5 below, and 10
    // on the left as on the right (1.3 and 0.8 mm on the phone)
    expect([box?.style.width, box?.style.height]).toEqual(["252px", "192px"]);
    expect(box?.style.clipPath).toMatch(/^inset\(-18px -10px -5px -10px round [\d.]+px\)$/);
    expect([ui.canvas.style.left, ui.canvas.style.top]).toEqual(["-25px", "-25px"]);
    expect([ui.canvas.style.width, ui.canvas.style.height]).toEqual(["302px", "242px"]);
    view.unmount();
    // its own place given back as it leaves
    expect([ui.canvas.style.left, ui.canvas.style.width]).toEqual(["", ""]);
  });
});

describe("the drawn phone's screen", () => {
  it("is filtered where the phone is drawn smaller than its pixels, each pixel its nearest everywhere else", async () => {
    const face = SKIN_FACES[0]?.face;
    if (!face) throw new Error("no face");
    // laid out at the window's own ratio, and finer (a phone too large for the stage even at scale 1)
    for (const [dpr, want] of [
      [1, ""],
      [1.125, "auto"],
    ] as const) {
      const h = await started();
      const p = genericPresenter(face, null);
      const pose = Math.max(0, face.poses.length - 1);
      const scene = p.layout({ pose, views: p.shown(pose), scale: 1, dpr, corner: 1 });
      const ui = testPhoneUi();
      const view = renderIn(
        h,
        <TooltipProvider>
          <PhoneUiContext value={ui}>
            <div data-phone-keys="">
              <SceneView presenter={p} scene={scene} status={{ ...emptyStatus(), powered: true }} />
            </div>
          </PhoneUiContext>
        </TooltipProvider>,
      );
      expect(ui.canvas.parentElement?.hasAttribute("data-lcd")).toBe(true);
      expect(ui.canvas.style.imageRendering, String(dpr)).toBe(want);
      view.unmount();
      // its own drawing given back as it leaves
      expect(ui.canvas.style.imageRendering).toBe("");
    }
  });
});
