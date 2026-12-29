// SPDX-License-Identifier: MPL-2.0
// Which look and views a phone shows: the order the look is resolved in and what is said when the one named is missing;
// the views the options tick; the demo core's test package of four views in a row at one physical scale; the looks a
// phone is offered.

import { describe, expect, it } from "vitest";

import { demoViewsSkin } from "../../core/mock";
import type { Face, Skin } from "../../core/types";
import { barFace, photoSkin } from "../../test/skins";
import { presenterOf, shownSkin } from "./shown";
import { exposedIn } from "./scene";
import { stageOf } from "../../features/phone/stage/stageGeometry";
import { posesOfFace } from "../../core/mockDemos";
import {
  moveWords,
  nextMove,
  offeredSkins,
  only,
  posesListed,
  poseWords,
  showingWords,
  shownPose,
  shownViews,
  ticked,
} from "./views";

const GENERIC: Skin = {
  package: "",
  id: "generic",
  kind: "generic",
  installed: false,
  title: "",
  package_title: "a drawn phone",
  swatch: null,
  views: [],
  colours: [],
};

/** A picture look of package `pkg`, id `id`, one front view. */
function photo(pkg: string, id = "main", title = "", installed = false): Skin {
  return {
    ...photoSkin([600, 1400], [40, 60, 520, 1280], [172, 300, 256, 256]),
    package: pkg,
    id,
    title,
    installed,
  };
}

const KEYS =
  "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end volup voldown power hook charger headset simout";

/** The demo board's face with the demo's four views and the built-in Generic phone. */
function demoFace(): Face {
  return barFace(128, 128, [demoViewsSkin(), GENERIC], KEYS.split(" "));
}

describe("the skin shown", () => {
  const face = barFace(128, 128, [photo("rh-20", "grey"), photo("mine", "red"), photo("mine", "blue"), GENERIC]);

  it("is the one named, of the look's kind", () => {
    const s = shownSkin(face, "photo", "mine/blue");
    expect(s.presenter.skin?.id).toBe("blue");
    expect(s.missing).toBeNull();
    expect(shownSkin(face, "drawn", "generic").presenter.kind).toBe("generic");
  });

  it("else another of the same package, else the look's first, else Generic — and says so once", () => {
    const other = shownSkin(face, "photo", "mine/green");
    expect(other.presenter.skin?.package).toBe("mine");
    expect(other.presenter.skin?.id).toBe("red");
    expect(other.missing).toBe("Showing Phone photo — mine: skin mine/green missing");
    const gone = shownSkin(face, "photo", "theirs/x");
    expect(gone.presenter.skin?.package).toBe("rh-20");
    expect(gone.missing).toMatch(/^Showing Phone photo.*: skin theirs\/x missing$/);
    const none = shownSkin(barFace(128, 128, [GENERIC]), "photo", "rh-20/grey");
    expect(none.presenter.kind).toBe("generic");
    expect(none.missing).toBe("Showing Generic: skin rh-20/grey missing");
  });

  it("follows the look, which wins over a reference of the other kind, and says nothing then", () => {
    const s = shownSkin(face, "drawn", "rh-20/grey");
    expect(s.presenter.kind).toBe("generic");
    expect(s.missing).toBeNull();
    expect(shownSkin(face, "photo", "").presenter.skin?.package).toBe("rh-20");
    expect(shownSkin(face, "photo", "").missing).toBeNull();
  });

  it("reads a bare package's id as its first skin, and an id the package had", () => {
    expect(shownSkin(face, "photo", "mine").presenter.skin?.id).toBe("red");
    expect(shownSkin(face, "drawn", "drawn").presenter.skin?.id).toBe("generic");
  });
});

describe("the views shown", () => {
  const face = demoFace();
  const skin = face.skins[0];
  const p = skin ? presenterOf(face, skin) : null;
  if (!p) throw new Error("no presenter of the four views");

  it("are the options' that the skin has, in the sides' order — else its front", () => {
    expect(p.views(0).map((v) => v.id)).toEqual(["front", "back", "left", "right"]);
    expect(shownViews(p, 0, [])).toEqual(["front"]);
    expect(shownViews(p, 0, ["left", "front", "elsewhere"])).toEqual(["front", "left"]);
    expect(shownViews(p, 0, ["elsewhere"])).toEqual(["front"]);
    // a view whose picture could not be loaded is not shown
    expect(shownViews(p, 0, ["front", "back"], ["back"])).toEqual(["front"]);
    expect(shownViews(p, 0, ["back"], ["back"])).toEqual(["front"]);
  });

  it("are ticked and unticked, never none, another skin's ids kept", () => {
    expect(ticked(p, 0, [], ["front"], "back", true)).toEqual(["front", "back"]);
    expect(ticked(p, 0, ["front", "left", "top-of-another"], ["front", "left"], "back", true)).toEqual([
      "front",
      "back",
      "left",
      "top-of-another",
    ]);
    expect(ticked(p, 0, ["front", "back"], ["front", "back"], "front", false)).toEqual(["back"]);
    // the last one shown stays
    expect(ticked(p, 0, ["back"], ["back"], "back", false)).toEqual(["back"]);
    expect(only(p, 0, ["front", "back", "x"], "left")).toEqual(["left", "x"]);
  });

  it("are said in words", () => {
    const v = p.views(0);
    expect(showingWords(v.slice(0, 1))).toBe("Showing front");
    expect(showingWords(v.slice(0, 2))).toBe("Showing front and back");
    expect(showingWords(v)).toBe("Showing front, back, left and right");
  });

  it("stand in a row at one physical scale, on one floor, the anchor the front", () => {
    for (const [scale, dpr] of [
      [1, 1],
      [2, 1],
      [3, 1.5],
    ] as const) {
      const one = p.layout({ pose: 0, views: ["front"], scale, dpr });
      const s = p.layout({ pose: 0, views: ["front", "back", "left", "right"], scale, dpr });
      expect(s.items.map((i) => i.view)).toEqual(["left", "front", "right", "back"]);
      expect(s.items[s.anchor]?.view).toBe("front");
      // the front as it is alone: its picture's laying, its screen pixel-exact
      const front = s.items[s.anchor];
      const alone = one.items[0];
      expect(front?.picture).toEqual(alone?.picture);
      expect(front?.screens[0]?.exact).toEqual(alone?.screens[0]?.exact);
      // one physical scale (ten picture pixels a millimetre in all four): a side's body as high as the front's, and
      // 140 picture pixels where the front's frame is 520
      const left = s.items[0];
      if (!left || !front) throw new Error("no items");
      expect(left.body.h).toBeCloseTo(front.body.h, 0);
      expect(left.body.w / front.body.w).toBeCloseTo(140 / 520, 1);
      // one floor; side by side, none overlapping
      for (const i of s.items) expect(i.floor).toBeCloseTo(front.floor, 6);
      for (let k = 1; k < s.items.length; k++) {
        const a = s.items[k - 1];
        const b = s.items[k];
        if (a && b) expect(b.box.x).toBeCloseTo(a.box.x + a.box.w, 6);
      }
      // the back's second placement of the main display: drawn as a copy, not on the grid
      const back = s.items.find((i) => i.view === "back");
      expect(back?.screens).toHaveLength(1);
      expect(back?.screens[0]?.display).toBe(0);
      expect(back?.screens[0]?.exact).toBeNull();
      expect(s.items.filter((i) => i.screens.some((x) => x.exact !== null))).toHaveLength(1);
      // the stage: the halo on the front, a floor's shadow each
      const g = stageOf(s);
      expect(g.anchor).toEqual(front.box);
      expect(g.floors).toHaveLength(4);
      expect(stageOf(one).floors).toEqual([]);
    }
  });

  it("expose a key once, in the first view that places it, and the side keys on the sides", () => {
    const s = p.layout({ pose: 0, views: ["front", "left", "right"], scale: 2, dpr: 1 });
    const at = (n: string) => face.names.indexOf(n);
    expect(s.items[exposedIn(s, at("5"))]?.view).toBe("front");
    expect(s.items[exposedIn(s, at("volup"))]?.view).toBe("left");
    expect(s.items[exposedIn(s, at("power"))]?.view).toBe("right");
    expect(exposedIn(s, at("hook"))).toBe(-1);
    // a key on the left view is hit there, and is the phone's key
    const left = s.items.find((i) => i.view === "left");
    const vol = left?.places.find((x) => "key" in x && x.key === at("volup"));
    // its chord ring, as the pointer takes it
    if (!vol || !("polygon" in vol.shape)) throw new Error("no volume key on the left view");
    const xs = vol.shape.polygon.map(([x]) => x);
    const ys = vol.shape.polygon.map(([, y]) => y);
    const mid = (v: number[]) => (Math.min(...v) + Math.max(...v)) / 2;
    expect(p.hit(s, mid(xs), mid(ys))).toEqual({ device: "phone", key: at("volup") });
  });
});

describe("the skins offered", () => {
  it("are the phone's photos and Generic", () => {
    expect(offeredSkins(barFace(128, 128, [photo("rh-20", "grey")])).map((x) => x.kind)).toEqual([
      "picture",
      "generic",
    ]);
  });
});

describe("the pose shown", () => {
  const poses = posesOfFace(["1", "volup"]);
  const face = { poses };
  it("is the one chosen where the face has it, else the face's first", () => {
    expect(shownPose({ face })).toBe(0);
    expect(shownPose({ face, pose: 1 })).toBe(1);
    expect(shownPose({ face, pose: 2 })).toBe(0);
    expect(shownPose({ face, pose: -1 })).toBe(0);
    // a phone of one pose: its only one
    expect(shownPose({ face: { poses: [] }, pose: 1 })).toBe(0);
  });

  it("is said in words, and a move is named for the pose it leads to", () => {
    expect(poses.map((p) => p.id)).toEqual(["closed", "open"]);
    expect(poseWords(poses[1] ?? { id: "", title: "" })).toBe("The phone is open");
    expect(moveWords(poses[0] ?? { id: "", title: "" })).toBe("Close the phone");
    expect(moveWords({ id: "folded", title: "" })).toBe("Show it folded");
  });

  it("has one next move, with the words its button has in every pose", () => {
    const both = ["Open", "Close"];
    expect(nextMove({ face })).toEqual({ to: 1, id: "open", word: "Open", title: "Open the phone", words: both });
    expect(nextMove({ face, pose: 1 })).toEqual({
      to: 0,
      id: "closed",
      word: "Close",
      title: "Close the phone",
      words: both,
    });
    // one held sideways once it is open: what opens is its lid
    const sideways = { poses: poses.map((p) => (p.id === "open" ? { ...p, hold: "right" as const } : p)) };
    expect([0, 1].map((pose) => nextMove({ face: sideways, pose })?.word)).toEqual(["Open lid", "Close lid"]);
    // a phone of one pose, and a pose that leads nowhere
    expect(nextMove({ face: { poses: [] } })).toBeNull();
    expect(nextMove({ face: { poses: poses.map((p) => ({ ...p, next: [] })) } })).toBeNull();
  });

  it("is chosen from a list only where one button does not go through all of them", () => {
    expect(posesListed(face)).toBe(false);
    expect(posesListed({ poses: [] })).toBe(false);
    expect(posesListed({ poses: poses.map((p) => ({ ...p, next: [] })) })).toBe(true);
    expect(posesListed({ poses: [...poses, ...poses.slice(0, 1)] })).toBe(true);
  });
});
