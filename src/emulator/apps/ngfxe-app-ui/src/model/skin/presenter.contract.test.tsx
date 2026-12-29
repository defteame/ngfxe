// SPDX-License-Identifier: MPL-2.0
// The presenters' contract: one suite run against each presenter over the same faces (the registered boards' as the
// shell makes them, each with its built-in picture look and Generic, and a test phone that opens, of two poses and two
// displays: `@ngfxe/core/skin-cases`, written by `cargo xtask gen ts` from the shell's skins and `ngfxe_skin`'s
// hit test), and Generic over the demo core's communicator. A new presenter passes it or is not a presenter. Keys are hit at their tap cases: a picture look's at the
// crate's (every point of its pictures, at several scales and pixel ratios), Generic's at its drawing's (a grid over
// each key's shape). The lights' cases need `Face.lights` (no view places a light without it).

import { glassOf, pictureSize } from "@ngfxe/core";
import { SKIN_FACES, type SkinCaseFace, type SkinCasePoint } from "@ngfxe/core/skin-cases";
import { act, fireEvent, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { communicatorOf } from "../../core/mockDemos";
import type { Face, PhoneStatus } from "../../core/types";
import { renderIn, started, testPhoneUi } from "../../test/harness";
import { barFace } from "../../test/skins";
import { genericPresenter } from "./genericPresenter";
import { laidDisplay, scaleDisplay } from "./layout";
import { PhoneUiContext } from "../../features/phone/PhoneUi";
import { photoPresenter } from "./photoPresenter";
import { bySide, type Presenter } from "./presenter";
import { boundsOf } from "./drawn";
import { contains, pictureToScene, PHONE, type Box, type Hit, type Scene } from "./scene";
import { SceneView } from "../../features/phone/stage/SceneView";
import { emptyStatus } from "../status/status";

const SCALES = [1, 2, 3];
const DPRS = [1, 1.5, 2];

/** Each presenter of a face: one a picture look, and Generic in the face's first Generic skin. */
function presentersOf(face: Face): Presenter[] {
  const out: Presenter[] = [];
  for (const s of face.skins) {
    const p = s.kind === "picture" ? photoPresenter(face, s) : null;
    if (p) out.push(p);
  }
  out.push(genericPresenter(face, face.skins.find((s) => s.kind === "generic") ?? null));
  return out;
}

const name = (p: Presenter) => (p.skin ? `${p.kind} ${p.skin.package || p.skin.id}/${p.skin.id}` : p.kind);
const ref = (p: Presenter) => (p.skin ? (p.skin.package === "" ? p.skin.id : `${p.skin.package}/${p.skin.id}`) : "");
const poses = (face: Face) => Array.from({ length: Math.max(1, face.poses.length) }, (_, i) => i);
const ids = (p: Presenter, pose: number) => p.views(pose).map((v) => v.id);

/** Whether `inner` lies in `outer`, give or take a rounding. */
function holds(outer: Box, inner: Box): boolean {
  const e = 1e-6;
  return (
    inner.x >= outer.x - e &&
    inner.y >= outer.y - e &&
    inner.x + inner.w <= outer.x + outer.w + e &&
    inner.y + inner.h <= outer.y + outer.h + e
  );
}

/** A phone closed and another machine open, with no skin of its own. */
const COMMUNICATOR: SkinCaseFace = {
  name: "a communicator",
  face: communicatorOf(barFace(128, 128, [], "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end".split(" "))),
  cases: [],
};

const SUITE = [...SKIN_FACES, COMMUNICATOR].flatMap(({ name: faceName, face, cases }) =>
  presentersOf(face).map((p) => ({ title: `${faceName}: ${name(p)}`, face, cases, p })),
);

describe.each(SUITE)("the presenter — $title", ({ face, cases, p }) => {
  it("shows each pose's views and no other's", () => {
    const every = new Set(poses(face).flatMap((pose) => ids(p, pose)));
    for (const pose of poses(face)) {
      const mine = p.views(pose);
      for (const v of mine) expect(v.poses.length === 0 || v.poses.includes(pose), v.id).toBe(true);
      expect(bySide(mine).map((v) => v.id)).toEqual(mine.map((v) => v.id));
      const shown = p.shown(pose);
      expect(shown.length).toBe(1);
      expect(mine.map((v) => v.id)).toEqual(expect.arrayContaining(shown));
      // every view of every pose asked for: only this pose's are laid out
      const scene = p.layout({ pose, views: [...every], scale: 2, dpr: 1 });
      expect(scene.pose).toBe(pose);
      expect(scene.items.map((i) => i.view).sort()).toEqual(mine.map((v) => v.id).sort());
      expect(new Set(scene.items.map((i) => i.device))).toEqual(new Set([PHONE]));
    }
    if (face.poses.length > 1) {
      // the poses share no view, here: each shows its own
      const [a, b] = [ids(p, 0), ids(p, 1)];
      expect(a.filter((v) => b.includes(v))).toEqual([]);
    }
  });

  it("lays its boxes out round its screens, the main display (a communicator's seen one) pixel-exact in the anchor", () => {
    for (const pose of poses(face)) {
      const own = scaleDisplay(face, pose);
      const laid = laidDisplay(face, own);
      for (const views of [p.shown(pose), ids(p, pose)]) {
        for (const scale of SCALES) {
          for (const dpr of DPRS) {
            const scene = p.layout({ pose, views, scale, dpr });
            const at = `pose ${pose}, ${views.join("+")}, ×${scale} at ${dpr}`;
            expect(scene.items.length, at).toBe(views.length);
            expect(
              holds(
                { x: 0, y: 0, w: scene.w, h: scene.h },
                scene.items[scene.anchor]?.box ?? { x: -1, y: 0, w: 0, h: 0 },
              ),
              at,
            ).toBe(true);
            for (const item of scene.items) {
              expect(holds({ x: 0, y: 0, w: scene.w, h: scene.h }, item.box), at).toBe(true);
              expect(holds(item.box, item.body), at).toBe(true);
              for (const s of item.screens) expect(holds(item.body, s.box), `${at}: ${item.view}`).toBe(true);
              expect(item.floor, at).toBeGreaterThan(item.body.y);
              expect(item.floor, at).toBeLessThanOrEqual(item.box.y + item.box.h + 1e-6);
            }
            // one floor
            expect(new Set(scene.items.map((i) => Math.round(i.floor * 1000))).size, at).toBe(1);
            // the anchor: the first shown (in the sides' order) that places that display, else the first
            const order = bySide(p.views(pose).filter((v) => views.includes(v.id)));
            const anchor = order.find((v) => v.displays.includes(own)) ?? order[0];
            expect(scene.items[scene.anchor]?.view, at).toBe(anchor?.id);
            // the display: exact in the anchor alone, on scale × its pixels in device pixels, a monochrome one's as high
            // as its cells are
            const [across, down] = pictureSize(laid.lcd_w, laid.lcd_h, Math.trunc(scale), glassOf(laid));
            const exact = scene.items.flatMap((i, k) =>
              i.screens.filter((s) => s.exact !== null).map((s) => ({ s, k })),
            );
            const shownMain = anchor?.displays.includes(own) === true;
            expect(exact.length, at).toBe(shownMain ? 1 : 0);
            for (const { s, k } of exact) {
              expect(k, at).toBe(scene.anchor);
              expect(s.display, at).toBe(own);
              expect([s.exact?.w, s.exact?.h], at).toEqual([across, down]);
              expect(s.box.w * dpr, at).toBeCloseTo(across, 6);
              expect(s.box.h * dpr, at).toBeCloseTo(down, 6);
              expect(s.centre[0], at).toBeCloseTo(s.box.x + s.box.w / 2, 6);
              expect(s.centre[1], at).toBeCloseTo(s.box.y + s.box.h / 2, 6);
            }
          }
        }
      }
    }
  });

  it("keeps the phone one size in every pose", () => {
    if (face.poses.length < 2 || p.kind !== "picture") return;
    // each view's picture pixels a millimetre agree (its `scale`): the bodies' heights over their frames' are one
    const k = poses(face).map((pose) => {
      const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1 });
      const item = scene.items[0];
      const v = p.skin?.views.find((x) => x.id === item?.view);
      return (item?.body.h ?? 0) / (v?.frame[3] ?? 1);
    });
    expect(k[0]).toBeCloseTo(k[1] ?? 0, 2);
  });

  it("says its physical scale where its skin measures the phone: the scene grows with the scale", () => {
    for (const pose of poses(face)) {
      const views = p.shown(pose);
      const perMm = p.perMm({ pose, views });
      const item = p.layout({ pose, views, scale: 1, dpr: 1 }).items[0];
      const v = p.skin?.views.find((x) => x.id === item?.view);
      if (p.kind !== "picture" || !v?.scale) {
        expect(perMm).toBeNull();
        continue;
      }
      // the body's device pixels at scales 1 and 3 over its millimetres (the picture's frame by its own scale)
      const mm = v.frame[3] / v.scale;
      for (const scale of [1, 3]) {
        const body = p.layout({ pose, views, scale, dpr: 2 }).items[0]?.body.h ?? 0;
        expect((body * 2) / mm / scale, `pose ${pose} ×${scale}`).toBeCloseTo(perMm ?? NaN, 0);
      }
    }
  });

  it("hits every key a view places at its tap cases, and at no other", () => {
    const expected = (pt: SkinCasePoint): Hit | null =>
      pt.key !== undefined
        ? { device: PHONE, key: pt.key }
        : pt.move !== undefined
          ? { device: PHONE, move: pt.move }
          : null;
    if (p.kind === "picture") {
      const mine = cases.filter((c) => c.skin === ref(p));
      expect(mine.length).toBeGreaterThan(0);
      for (const c of mine) {
        const pose = poses(face).find((x) => ids(p, x).includes(c.view));
        expect(pose, c.view).toBeDefined();
        const placed = p.views(pose ?? 0).find((v) => v.id === c.view);
        // every key and move the view places is among its cases' answers
        for (const k of placed?.keys ?? [])
          expect(
            c.points.some((pt) => pt.key === k),
            `${c.view}: key ${k}`,
          ).toBe(true);
        for (const m of placed?.moves ?? [])
          expect(
            c.points.some((pt) => pt.move === m),
            `${c.view}: move ${m}`,
          ).toBe(true);
        for (const scale of SCALES) {
          for (const dpr of DPRS) {
            const scene = p.layout({ pose: pose ?? 0, views: [c.view], scale, dpr });
            const item = scene.items[0];
            if (!item) throw new Error(`${c.view}: not laid out`);
            for (const pt of c.points) {
              const [x, y] = pictureToScene(item, ...pt.at) ?? [NaN, NaN];
              expect(p.hit(scene, x, y), `${c.view} ×${scale} at ${dpr}: (${pt.at.join(", ")})`).toEqual(expected(pt));
            }
          }
        }
      }
      return;
    }
    // Generic: its drawing's own shapes — every point of a grid over each key's box hits that key where the shape holds
    // it and never where it does not (a rounded corner, the curve round the navigation key, the ring's middle), so
    // the shape drawn is the shape taken; nothing on a screen or on the ground
    for (const pose of poses(face)) {
      for (const scale of SCALES) {
        for (const dpr of DPRS) {
          const scene = p.layout({ pose, views: p.shown(pose), scale, dpr });
          const item = scene.items[0];
          if (!item) throw new Error("not laid out");
          const keys = item.places.flatMap((x) => ("key" in x ? [x.key] : []));
          expect(keys.sort((a, b) => a - b)).toEqual([...(p.views(pose)[0]?.keys ?? [])].sort((a, b) => a - b));
          expect(new Set(keys).size).toBe(keys.length);
          for (const place of item.places) {
            if (!("key" in place)) throw new Error("Generic places keys alone");
            const key = { device: PHONE, key: place.key };
            const b = boundsOf(place.shape);
            let inside = 0;
            for (let i = 0; i <= 8; i++) {
              for (let j = 0; j <= 8; j++) {
                const [x, y] = [b.x + 0.25 + ((b.w - 0.5) * i) / 8, b.y + 0.25 + ((b.h - 0.5) * j) / 8];
                const held = contains(place.shape, x, y);
                if (held) inside++;
                if (held) expect(p.hit(scene, x, y), `key ${place.key} at (${x}, ${y})`).toEqual(key);
                else expect(p.hit(scene, x, y), `key ${place.key} at (${x}, ${y})`).not.toEqual(key);
              }
            }
            // most of its box is the key (a ring's quarter the least of them)
            expect(inside, `key ${place.key}`).toBeGreaterThan(20);
            // just outside its box, it is not
            for (const [ox, oy] of [
              [b.x - 1, b.y + b.h / 2],
              [b.x + b.w + 1, b.y + b.h / 2],
              [b.x + b.w / 2, b.y - 1],
              [b.x + b.w / 2, b.y + b.h + 1],
            ] as const) {
              expect(p.hit(scene, ox, oy)).not.toEqual(key);
            }
          }
          for (const s of item.screens) expect(p.hit(scene, s.centre[0], s.centre[1])).toBeNull();
          expect(p.hit(scene, item.box.x + item.box.w - 0.5, item.box.y + item.box.h - 0.5)).toBeNull();
        }
      }
    }
  });

  it("shades a key down in every shown view that places it, and no other key; draws the canvas at the anchor's main display", async () => {
    const h = await started();
    for (const pose of poses(face)) {
      const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1 });
      const placed = [
        ...new Set(
          p
            .views(pose)
            .filter((v) => p.shown(pose).includes(v.id))
            .flatMap((v) => v.keys),
        ),
      ];
      const down = placed[Math.floor(placed.length / 2)];
      if (down === undefined) continue;
      const status: PhoneStatus = { ...emptyStatus(), powered: true, keys_down: [down] };
      const ui = testPhoneUi();
      const view = renderIn(
        h,
        <TooltipProvider>
          <PhoneUiContext value={ui}>
            <div data-phone-keys="">
              <SceneView presenter={p} scene={scene} status={status} />
            </div>
          </PhoneUiContext>
        </TooltipProvider>,
      );
      const root = view.container;
      for (const k of placed) {
        const els = root.querySelectorAll(`[data-key="${CSS.escape(face.names[k] ?? "")}"]`);
        expect(els.length, `pose ${pose}: key ${face.names[k]}`).toBe(scene.items.length);
        for (const el of els)
          expect(el.getAttribute("aria-pressed"), face.names[k]).toBe(k === down ? "true" : "false");
      }
      // the one live canvas: at the anchor's main display, where the scene shows it
      const lcds = root.querySelectorAll<HTMLElement>("[data-lcd]");
      const anchor = scene.items[scene.anchor];
      const main = anchor?.screens.find((s) => s.exact !== null && s.display === 0);
      expect(lcds.length, `pose ${pose}`).toBe(main ? 1 : 0);
      if (main && anchor) {
        const lcd = lcds[0];
        expect(lcd?.contains(ui.canvas)).toBe(true);
        expect(lcd?.style.width).toBe(`${main.box.w}px`);
        expect(lcd?.style.height).toBe(`${main.box.h}px`);
        if (lcd?.style.left) {
          expect(Number.parseFloat(lcd.style.left)).toBeCloseTo(main.box.x - anchor.body.x, 6);
          expect(Number.parseFloat(lcd.style.top)).toBeCloseTo(main.box.y - anchor.body.y, 6);
        }
      }
      view.unmount();
    }
  });

  it("lies over a screen it is cut through for: clipped off a colour display, whole over a monochrome one's glass", async () => {
    if (p.kind !== "picture") return;
    const h = await started();
    // the picture as the page reads it back: clear at its display's centre
    const context = new Proxy(
      {},
      {
        get: (_, k) => (k === "getImageData" ? () => ({ data: new Uint8ClampedArray(4) }) : () => undefined),
        set: () => true,
      },
    );
    const read = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context as never);
    try {
      for (const pose of poses(face)) {
        const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1 });
        if (!scene.items[scene.anchor]?.screens.some((s) => s.exact !== null)) continue;
        const view = renderIn(
          h,
          <TooltipProvider>
            <PhoneUiContext value={testPhoneUi()}>
              <SceneView presenter={p} scene={scene} status={{ ...emptyStatus(), powered: true }} />
            </PhoneUiContext>
          </TooltipProvider>,
        );
        const picture = await waitFor(() => {
          const el = view.container.querySelector<HTMLImageElement>("img[alt]:not([alt=''])");
          if (!el) throw new Error("the picture is not drawn yet");
          return el;
        });
        fireEvent.load(picture);
        expect(picture.style.zIndex, `pose ${pose}`).toBe("1");
        if (glassOf(face) === null) expect(picture.style.clipPath, `pose ${pose}`).toMatch(/^path\(evenodd, /);
        else expect(picture.style.clipPath, `pose ${pose}`).toBe("");
        view.unmount();
      }
    } finally {
      read.mockRestore();
    }
  });

  it("shades two keys two pointers hold at once, each in every shown view that places it, and no other key", async () => {
    const h = await started();
    for (const pose of poses(face)) {
      const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1 });
      const placed = [
        ...new Set(
          p
            .views(pose)
            .filter((v) => p.shown(pose).includes(v.id))
            .flatMap((v) => v.keys)
            .filter((k) => face.kinds[k] !== "plug"),
        ),
      ];
      const [a, b] = [placed[0], placed.at(-1)];
      if (a === undefined || b === undefined || a === b) continue;
      const ui = testPhoneUi();
      ui.setHeld(1, a);
      ui.setHeld(2, b);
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
      for (const k of placed) {
        const els = view.container.querySelectorAll(`[data-key="${CSS.escape(face.names[k] ?? "")}"]`);
        expect(els.length, `pose ${pose}: key ${face.names[k]}`).toBeGreaterThan(0);
        for (const el of els)
          expect(el.getAttribute("aria-pressed"), face.names[k]).toBe(k === a || k === b ? "true" : "false");
      }
      view.unmount();
    }
  });

  it("releases what was held when it stops", async () => {
    const h = await started();
    const press = vi.spyOn(h.core, "pressKey");
    const pose = poses(face).at(-1) ?? 0;
    const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1 });
    const ui = testPhoneUi(h.core);
    const view = renderIn(
      h,
      <TooltipProvider>
        <PhoneUiContext value={ui}>
          <SceneView presenter={p} scene={scene} status={{ ...emptyStatus(), powered: true }} />
        </PhoneUiContext>
      </TooltipProvider>,
    );
    const k = p.views(pose)[0]?.keys[0];
    if (k === undefined) throw new Error("no key placed");
    const el = view.container.querySelector(`[data-key="${CSS.escape(face.names[k] ?? "")}"]`);
    if (!el) throw new Error("the key is not drawn");
    act(() => {
      fireEvent.pointerDown(el, { button: 0, pointerId: 1 });
    });
    expect(press).toHaveBeenLastCalledWith(k, true);
    expect(ui.holding(1)).toBe(k);
    // a second pointer on another key the view places, where it has one: both let go when it stops
    const k2 = p.views(pose)[0]?.keys.find((x) => x !== k && face.kinds[x] !== "plug");
    const el2 =
      k2 === undefined ? null : view.container.querySelector(`[data-key="${CSS.escape(face.names[k2] ?? "")}"]`);
    if (el2) {
      act(() => {
        fireEvent.pointerDown(el2, { button: 0, pointerId: 2 });
      });
      expect(ui.held).toEqual(new Set([k, k2]));
    }
    view.unmount();
    expect(press).toHaveBeenCalledWith(k, false);
    if (el2) expect(press).toHaveBeenCalledWith(k2, false);
    expect(ui.pointers().size).toBe(0);
  });
});

describe("the contract's faces", () => {
  it("hold a test phone that opens, of two poses and two displays, beside every registered board's", () => {
    const fold = SKIN_FACES.at(-1)?.face;
    expect(fold?.poses.map((p) => p.id)).toEqual(["closed", "open"]);
    expect(fold?.displays.map((d) => d.id)).toEqual(["main", "cover"]);
    expect(SKIN_FACES.length).toBeGreaterThanOrEqual(3);
    for (const { face } of SKIN_FACES)
      expect(face.skins.some((s) => s.package === "" && s.id === "generic")).toBe(true);
  });

  it("show the test fold's poses each with its own display, the photo's and Generic's alike", () => {
    const fold = SKIN_FACES.at(-1)?.face;
    if (!fold) throw new Error("no fold");
    for (const p of presentersOf(fold)) {
      const closed: Scene = p.layout({ pose: 0, views: p.shown(0), scale: 2, dpr: 1 });
      const open: Scene = p.layout({ pose: 1, views: p.shown(1), scale: 2, dpr: 1 });
      expect(
        closed.items.flatMap((i) => i.screens.map((s) => s.display)),
        name(p),
      ).toEqual([1]);
      expect(
        open.items.flatMap((i) => i.screens.map((s) => s.display)),
        name(p),
      ).toEqual([0]);
      // closed, the keypad is not reached: no key of it is placed
      const five = fold.names.indexOf("5");
      expect(
        closed.items.some((i) => i.places.some((x) => "key" in x && x.key === five)),
        name(p),
      ).toBe(false);
    }
  });
});
