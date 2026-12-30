// SPDX-License-Identifier: MPL-2.0
// One bar for every phone: the same items in the same order, whatever the phone, its position and the window (the way it
// is shown is not asked: `BarNow` has no word of it). All a phone may do without is the lid's button; a phone's window has
// room for all the rest from 320 px up, each at the length counted for it.

import { EVERY_KEY_FACE } from "@ngfxe/core/key-faces";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

import { lineShape, type LineHas } from "../../../shared/layout/line";
import { barShape, type BarShape } from "../../../shared/layout/shell";
import { runningStore, type Harness } from "../../../test/harness";
import { barItems, type BarNow, type BarPlace } from "./bar";
import { METERS } from "./meters";

let h: Harness;
beforeAll(async () => {
  h = await runningStore("phone:everyday");
});
afterAll(() => {
  h.store.getState().stop(true);
});

const PHONES = EVERY_KEY_FACE.map(({ product, poses }) => ({ product, face: { poses: poses ?? [] } }));
/** A phone's windows, upright and on their sides, and computers'. */
const NARROW = [320, 360, 375, 390, 412, 430, 568, 667, 844, 932];
const WIDE = [640, 768, 1024, 1280, 1920];

const items = (place: BarPlace, phone: BarNow["phone"], shape: BarShape) => {
  const { phone: running, dsp } = h.store.getState();
  if (running === null) throw new Error("no phone runs");
  const all = barItems(place, {
    phone,
    meters: { status: running.status, dsp, shape, sound: "on", asks: { camera: null, mic: null }, failed: false },
  });
  return { status: all.status.map((m) => m.id), controls: all.controls.map((c) => c.id) };
};
/** Each position a phone may be in, or the one it has. */
const positions = (face: (typeof PHONES)[number]["face"]) =>
  face.poses.length === 0 ? [{ face }] : face.poses.map((_, pose) => ({ face, pose }));

describe("the app's bar", () => {
  it.each(PHONES)("holds the same for the $product as for every phone, in one order", ({ face }) => {
    const opens = face.poses.length > 1;
    const move = opens ? ["move"] : [];
    for (const phone of positions(face)) {
      for (const width of NARROW)
        for (const form of ["row", "rail"] as const)
          for (const told of [false, true]) {
            const shape = lineShape(form, width - (form === "rail" ? 14 : 0), { lid: opens, told: opens && told });
            const all = items("bar", phone, shape);
            expect(all.status.slice(0, 3)).toEqual(["speed", "network", "sound"]);
            expect(all.controls).toEqual([...move, "view", "app", "hide"]);
            // each has a length of its own; the speed's and the lid's by the form they have
            const { number, told: whole, ...long } = shape.long;
            expect(Object.keys({ ...long, ...(number && { speed: number }), ...(whole && { move: whole }) })).toEqual(
              expect.arrayContaining([...all.status.slice(0, 3), ...all.controls]),
            );
          }
      for (const width of WIDE)
        expect(items("end", phone, barShape(width)).controls).toEqual([...move, "view", "size"]);
    }
  });

  it("has its status in the registry's order in every window, whatever is live or wrong", () => {
    const order = METERS.map((m) => m.id);
    const phone = { face: { poses: [] } };
    for (const has of [{}, { lamps: 2 }, { lamps: 2, unsaved: true, held: true }] satisfies LineHas[])
      for (const lid of [false, true])
        for (const width of NARROW) {
          const { status } = items("bar", phone, lineShape("row", width, { ...has, lid }));
          expect(status).toEqual(order.filter((id) => status.includes(id)));
        }
  });
});
