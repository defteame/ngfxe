// SPDX-License-Identifier: MPL-2.0
// The computer's names for a phone's keys (`./keyLabels.ts`), on every phone, in each of its positions, as a PC and as
// a Mac write them: a key pressed by its name is the phone's that carries it, and each key has a name, or the
// computer's own key is called the same, or it is one of those that have none. Drawn and on the phones' photos, no
// name lies over another key, a display or another name, or stands out of the stage.

import { type KeyBindings, reachedOn, targetOf, WEB_DEFAULT_KEYS } from "@ngfxe/core";
import { boundOn, EVERY_KEY_FACE } from "@ngfxe/core/key-faces";
import { SKIN_FRAMES } from "@ngfxe/core/skin-cases";
import { afterEach, describe, expect, it, vi } from "vitest";

import { keymapInfo } from "../../core/bindings";
import { faceOutline } from "../../core/mockOutlines";
import type { Face } from "../../core/types";
import { inside } from "../../test/shapes";
import { barFace } from "../../test/skins";
import { genericPresenter } from "./genericPresenter";
import { keyLabels, placeLabels, type KeyLabel } from "./keyLabels";
import { capOf, otherName } from "./keycaps";
import { contains, PHONE, type Box, type Scene, type Shape } from "./scene";

const PHONES = EVERY_KEY_FACE.map((f): Face => ({ ...barFace(f.lcd_w, f.lcd_h), poses: [], ...f }));
const SYSTEMS = [false, true];

afterEach(() => {
  vi.unstubAllGlobals();
});

const system = (mac: boolean) => {
  vi.stubGlobal("navigator", { platform: mac ? "MacIntel" : "Win32", userAgent: "" });
};

/** The positions of a phone, or its one. */
const positions = (face: Face): number[] => (face.poses.length === 0 ? [0] : face.poses.map((_, i) => i));

/** The key map for `face`, as a core reads it. */
const mapFor = (face: Face): KeyBindings => boundOn(WEB_DEFAULT_KEYS, face);

/** The phone's keys pressed by what a name says: the map's line whose words it is, or each arrow's with them held. */
function pressedBy(text: string, b: KeyBindings, reached: (key: string) => boolean): string[] {
  const arrows = / arrows$/.exec(text);
  const said = arrows === null ? [text] : ["Up", "Down", "Left", "Right"].map((k) => heldArrow(text, k));
  return said.map((words) => {
    const hit = new Set(
      b.keys.filter((k) => capOf(k.text).text === words).map((k) => targetOf(b, k.code, k.mods, reached)),
    );
    expect(hit.size, words).toBe(1);
    return [...hit][0] ?? "";
  });
}
const heldArrow = (text: string, way: string): string => {
  const held = text.replace(/ arrows$/, "");
  const arrow = capOf(way).text;
  return held.startsWith("⌃") ? `${held}${arrow}` : `${held} ${arrow}`;
};

describe("the computer's names on a phone", () => {
  it.each(SYSTEMS)("press the key that carries them, on every phone in each position (a Mac: %s)", (mac) => {
    system(mac);
    let named = 0;
    for (const face of PHONES) {
      const b = mapFor(face);
      const { bindings } = keymapInfo(b, null);
      for (const pose of positions(face)) {
        const reached = reachedOn(face, pose);
        for (const { keys, text } of keyLabels(face, bindings, pose)) {
          const at = `${face.title} ${String(pose)}: ${text}`;
          expect(new Set(pressedBy(text, b, reached)), at).toEqual(new Set(keys.map((k) => face.names[k])));
          named += 1;
        }
      }
    }
    expect(named).toBeGreaterThan(60);
  });

  it("leave no key unsaid but those that the lists alone have", () => {
    system(false);
    const unsaid = new Set<string>();
    for (const face of PHONES) {
      const { bindings } = keymapInfo(mapFor(face), null);
      for (const pose of positions(face)) {
        const reached = reachedOn(face, pose);
        const labels = keyLabels(face, bindings, pose);
        face.names.forEach((name, k) => {
          if (face.kinds[k] !== "press" || !reached(name) || labels.some((l) => l.keys.includes(k))) return;
          // pressed by its own sign, or by a key of the same name
          const own = name.replace(/^kb-/, "");
          const same = (bindings[name] ?? []).some((key) => key.toLowerCase() === own);
          if (own.length > 1 && !same) unsaid.add(name);
        });
      }
    }
    expect([...unsaid].sort()).toEqual([
      // the core gives it the right soft key's keys on a phone without that one
      "back",
      // the computer's own types capitals by itself
      "kb-caps",
      // the computer's are called so too, or type the same sign
      ...["kb-ctrl", "kb-esc", "kb-fullstop", "kb-hash", "kb-lshift", "kb-rshift"],
      // the menus have it
      "power",
    ]);
  });

  it("are the shortest of a key's keys, none for one that types its sign, and none on Caps", () => {
    expect(otherName("lsk", ["Enter", "NumpadEnter", "F1"], false)).toBe("F1");
    expect(otherName("kb-menu", ["Alt+M", "F10", "ContextMenu"], false)).toBe("F10");
    expect(otherName("kb-menu", ["Alt+M", "F10", "ContextMenu"], true)).toBe("⌃⌥M");
    expect(otherName("kb-func", ["AltRight"], true)).toBe("Right Option");
    expect(["5", "#", "kb-a", "kb-hash"].map((k) => otherName(k, ["F5"], false))).toEqual(Array(4).fill(undefined));
    expect(["kb-caps", "kb-esc", "kb-enter", "up"].map((k) => otherName(k, ["Alt+C"], false))).toEqual([
      undefined,
      "Alt C",
      "Alt C",
      "Alt C",
    ]);
    expect(otherName("kb-esc", ["Escape"], false)).toBeUndefined();
    expect(otherName("kb-lshift", ["ShiftLeft"], false)).toBeUndefined();
    expect(otherName("power", [], false)).toBeUndefined();
  });
});

/** Whether a point of `box`, every second CSS pixel of it, is in `shape`. */
function covers(box: Box, shape: Shape): boolean {
  for (let x = box.x; x <= box.x + box.w; x += 2)
    for (let y = box.y; y <= box.y + box.h; y += 2) if (contains(shape, x, y)) return true;
  return false;
}

/** What is wrong with where the names stand on a scene in a stage of the size `room`, and how many found a place. */
function placed(face: Face, labels: readonly KeyLabel[], scene: Scene, room: { width: number; height: number }) {
  const at = placeLabels(face, labels, scene, room);
  const stage = {
    x: Math.min(0, (scene.w - room.width) / 2),
    y: Math.min(0, (scene.h - room.height) / 2),
    w: Math.max(scene.w, room.width),
    h: Math.max(scene.h, room.height),
  };
  const wrong = at.flatMap(({ keys, text, box }, i) => {
    const under = scene.items.flatMap((item) => [
      ...item.screens.map((s): Shape => ({ rect: s.box })),
      ...item.places.flatMap((p) => ("key" in p && keys.includes(p.key) ? [] : [p.shape])),
    ]);
    const others = at.slice(i + 1).map((l): Shape => ({ rect: l.box }));
    const bad = [...under, ...others].some((shape) => covers(box, shape)) || !inside(stage, box);
    return bad ? [text] : [];
  });
  return { wrong, count: at.length };
}

/** A phone's photos from the front, one for each of its positions that has one. */
const photosOf = (product: string) =>
  SKIN_FRAMES.filter((f) => f.look.startsWith(`${product.toLowerCase()}/`) && /^front(@|$)/.test(f.view));

/** A photo as a scene, `wide` CSS pixels across its keys, half as much free on each side of them. */
function photo(frame: (typeof SKIN_FRAMES)[number], names: readonly string[], wide: number): Scene {
  const rings = frame.keys.map((k) => ({ key: names.indexOf(k.key), chords: faceOutline(k.outline).chords }));
  const points = rings.flatMap((r) => r.chords);
  const xs = points.map(([x]) => x);
  const [left, top] = [Math.min(...xs), Math.min(...points.map(([, y]) => y))];
  const by = wide / (Math.max(...xs) - left);
  const on = (at: number, from: number) => (at - from) * by + wide / 2;
  const places = rings.map(({ key, chords }) => ({
    key,
    shape: { polygon: chords.map(([x, y]): [number, number] => [on(x, left), on(y, top)]) },
  }));
  const box = { x: 0, y: 0, w: 2 * wide, h: 4 * wide };
  const item = {
    device: PHONE,
    view: "front",
    side: "front" as const,
    box,
    body: box,
    floor: box.h,
    screens: [],
    places,
  };
  return { pose: 0, scale: 1, dpr: 1, w: box.w, h: box.h, anchor: 0, items: [{ ...item, picture: null }] };
}

describe("a name's place", () => {
  it("is clear of every other key, the displays and the other names, on every phone drawn", () => {
    system(false);
    for (const face of PHONES) {
      const { bindings } = keymapInfo(mapFor(face), null);
      const p = genericPresenter(face, null);
      for (const pose of positions(face)) {
        const labels = keyLabels(face, bindings, pose);
        for (const scale of [1, 2, 3]) {
          const scene = p.layout({ pose, views: p.shown(pose), scale, dpr: 1 });
          const { wrong, count } = placed(face, labels, scene, { width: scene.w + 120, height: scene.h + 40 });
          expect(wrong, `${face.title} ${String(pose)} ${String(scale)}`).toEqual([]);
          if (scale > 1) expect(count, `${face.title} ${String(pose)} ${String(scale)}`).toBeGreaterThan(0);
        }
      }
    }
  });

  it("is so on the phones' photos, small and large", () => {
    system(false);
    const seen = new Map<string, number>();
    for (const f of EVERY_KEY_FACE) {
      const face = PHONES.find((x) => x.names === f.names);
      if (face === undefined) continue;
      const { bindings } = keymapInfo(mapFor(face), null);
      for (const frame of photosOf(f.product)) {
        const [, position] = frame.view.split("@");
        const pose = position === undefined ? 0 : face.poses.findIndex((p) => p.id === position);
        const labels = keyLabels(face, bindings, pose);
        for (const wide of [150, 300, 700]) {
          const scene = photo(frame, f.names, wide);
          const { wrong, count } = placed(face, labels, scene, { width: scene.w, height: scene.h });
          expect(wrong, `${frame.look} ${frame.view} ${String(wide)}`).toEqual([]);
          if (wide === 700) seen.set(`${frame.look} ${frame.view}`, count);
        }
      }
    }
    // every photo carries names, a communicator's open and closed too
    expect([...seen].filter(([, count]) => count === 0)).toEqual([]);
    expect([...seen.keys()].filter((view) => view.includes("@"))).toHaveLength(2);
  });
});
