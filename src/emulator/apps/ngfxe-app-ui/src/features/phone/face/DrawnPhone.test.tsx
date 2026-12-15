// SPDX-License-Identifier: MPL-2.0
// The drawn phone on every face of the presenters' contract (`@ngfxe/core/skin-cases.json`: the registered boards' and
// a test phone that opens): its keys, the side keys' tooltip, its lights and sound shown on the phone, and no words
// under its screen (their levels are the status bar's).

import cases from "@ngfxe/core/skin-cases.json" with { type: "json" };
import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import type { Face, PhoneStatus } from "../../../core/types";
import { genericPresenter } from "../../../model/skin/genericPresenter";
import { shapePath } from "../../../model/skin/drawn";
import { emptyStatus, indicators } from "../../../model/status/status";
import { renderIn, started, testPhoneUi } from "../../../test/harness";
import { monoFace } from "../../../test/skins";
import { PhoneUiContext } from "../PhoneUi";
import { SceneView } from "../stage/SceneView";

const FACES = cases.faces as unknown as { name: string; face: Face }[];

async function drawn(face: Face, status: PhoneStatus, corner = 1) {
  const h = await started();
  const p = genericPresenter(face, null);
  const pose = Math.max(0, face.poses.length - 1);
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

describe.each(FACES)("the drawn phone — $name", ({ face }) => {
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
    // a board's centre key and push-to-talk key are the phone's, not the menu's
    for (const n of ["select", "ptt"]) {
      const k = face.names.indexOf(n);
      const reached = face.poses.length === 0 || (face.poses.at(-1)?.keys.includes(k) ?? false);
      if (k >= 0 && reached) expect(root.querySelector(`[data-key="${n}"]`), n).not.toBeNull();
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
    // their levels: the status bar's four indicators
    expect(indicators(status).map((i) => [i.kind, i.lit])).toEqual([
      ["light", true],
      ["keys", true],
      ["vibra", true],
      ["sound", true],
    ]);
    on.view.unmount();
  });
});

describe("the drawn phone's star key", () => {
  it("has the plus sign beside its asterisk, and key 0 its figure alone", async () => {
    const face = FACES[0]?.face;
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
    const face = FACES[0]?.face;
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
    const face = FACES[0]?.face;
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
