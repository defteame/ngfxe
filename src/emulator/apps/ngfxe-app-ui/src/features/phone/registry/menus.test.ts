// SPDX-License-Identifier: MPL-2.0
// One list for every phone: View's rows and App's tabs have one order and one name each, whatever the phone, its
// position, the way it is shown and the window. What a state forbids stays in its place, grey, and says why; what a phone
// can never use is left out, and such a row is one of the last, so no other moves for it.

import { EVERY_KEY_FACE } from "@ngfxe/core/key-faces";
import { paletteScore } from "@ngfxe/ui-kit/patterns/command-palette";
import { reasonOf } from "@ngfxe/ui-kit/registry";
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { communicatorOf, wideOf } from "../../../core/mockDemos";
import type { Face } from "../../../core/types";
import { closeUpFacts } from "../../../model/skin/closeUp";
import { hasWays, type ShownAs } from "../../../model/skin/shownAs";
import { runningStore, type Harness } from "../../../test/harness";
import { page } from "../../../test/page";
import { barFace } from "../../../test/skins";
import { itemsFor, titleOf, type Ctx, type Placed, type Placement } from "./commands";
import { sectionsShown, sheetPages, sheetTabs } from "./sections";

/** Whether the phone lies on its side in the window, as the page has laid it. */
const held = vi.hoisted(() => ({ lies: false }));
vi.mock("@ngfxe/ui-kit/frame", async (real) => ({
  ...(await real<typeof import("@ngfxe/ui-kit/frame")>()),
  heldLies: () => held.lies,
}));

let h: Harness;
beforeAll(async () => {
  h = await runningStore("phone:everyday");
});
afterAll(() => {
  h.store.getState().stop(true);
});
afterEach(() => {
  held.lies = false;
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

const COVER = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right select send end power".split(" ");
const PHONES: readonly (readonly [string, Face])[] = [
  ["demo communicator", communicatorOf(barFace(128, 128, [], COVER))],
  ["demo phone of one wide display", wideOf(barFace(128, 128, [], COVER))],
  ...EVERY_KEY_FACE.map((f) => [f.product, { ...barFace(f.lcd_w, f.lcd_h), ...f, poses: f.poses ?? [] }] as const),
];

/** View's rows, each by its one name. */
const ROWS: readonly (readonly [string, string])[] = [
  ["shown-as", "Shown as"],
  ["immersive", "Full screen"],
  ["size", "Screen size"],
  ["look", "Look"],
  // those some phones can never use
  ["pose", "Pose"],
  ["views", "Views"],
  ["precise-pen", "Precise pen"],
  ["command-words", "Display's words on the command keys"],
  ["turn-with", "Turn with my phone"],
  ["turn-round", "Turn the menus"],
];
const EVERYONES = ["immersive", "size", "look"];
const WAYS = ["as-large", "as-whole", "as-upright"];
/** The windows: a phone's that stands and one that lies, a computer's. */
const WINDOWS = [
  ["stands", 393, 700],
  ["lies", 852, 343],
  ["wide", 1440, 900],
] as const;

interface State {
  pose: number;
  shown: ShownAs | null;
  upright: boolean;
}
/** Every state a phone can be shown in. */
const states = (face: Face): State[] =>
  // a phone that doesn't open has the one position, which its face need not say
  Array.from({ length: Math.max(1, face.poses.length) }).flatMap((_, pose) =>
    (closeUpFacts(face, pose) === null ? [null] : (["whole", "large"] as const)).flatMap((shown) =>
      (shown === "large" ? [false, true] : [false]).map((upright) => ({ pose, shown, upright })),
    ),
  );

function placed(
  at: Placement,
  face: Face,
  { pose, shown, upright }: State,
  narrow: boolean,
  more: Partial<Ctx["s"]> = {},
) {
  const s = h.store.getState();
  if (s.phone === null) throw new Error("no phone runs");
  const phone = { ...s.phone, face, pose };
  const ctx: Ctx = {
    s: { ...s, phone, shownNow: shown, upright: upright ? { [phone.key]: true } : {}, ...more },
    immersive: false,
    narrow,
    finger: narrow,
    links: { site: null },
  };
  return itemsFor(at, ctx);
}
const nameOf = (g: Placed) => g.label ?? g.sub?.title ?? g.items[0]?.words;
const ids = (all: readonly Placed[]) => all.map((g) => g.id);

describe("View", () => {
  it("is asked of every phone there is, of those with more ways than one in all of them", () => {
    expect(PHONES.length).toBeGreaterThan(15);
    for (const [name, face] of PHONES) expect(states(face).length, name).toBeGreaterThan(0);
    // closed or not, whole, its display large, and that upright; the demo's two and each phone like them
    expect(PHONES.filter(([, f]) => hasWays(f)).map(([, f]) => states(f).length)).toEqual([4, 3, 4, 3]);
  });

  it("keeps the views' row in a position that has one view alone", async () => {
    const s = await runningStore("phone:two-pose", { mock: { skins: "poses" } });
    const { phone } = s.store.getState();
    if (phone === null) throw new Error("no phone runs");
    // its back is seen in the first position alone
    const skins = phone.face.skins.map((k) => ({
      ...k,
      views: k.views.map((v) => (v.side === "back" ? { ...v, poses: [0] } : v)),
    }));
    s.store.setState({ phone: { ...phone, face: { ...phone.face, skins } } });
    const views = (pose: number) => {
      s.store.getState().setPose(pose);
      return itemsFor("view", { s: s.store.getState(), immersive: false, narrow: true, links: null }).find(
        (g) => g.id === "views",
      );
    };
    const all = [views(0), views(1)];
    s.store.getState().stop(true);
    expect(all.map((g) => [g?.items.length, g && reasonOf(g)])).toEqual([
      [2, undefined],
      [1, "Close lid first"],
    ]);
  });

  it.each(PHONES)("has the %s's rows in the one order, by the one name, and moves none for a state", (_, face) => {
    for (const [window, width, height] of WINDOWS) {
      page(width, height, window !== "wide");
      const narrow = window !== "wide";
      const all = states(face).map((state) => placed("view", face, state, narrow));
      for (const rows of all) {
        const there = ids(rows);
        expect(rows.map((g) => [g.id, nameOf(g)])).toEqual(ROWS.filter(([id]) => there.includes(id)));
        // the ways are the first, on a phone with more than one; else only the last ones may be missing
        expect(there.includes("shown-as")).toBe(hasWays(face));
        expect(there).toEqual(expect.arrayContaining(EVERYONES));
        // a phone's rows are the same in every state, item for item
        expect(there).toEqual(ids(all[0] ?? []));
        const ways = rows.find((g) => g.id === "shown-as")?.items.map((i) => i.id) ?? [];
        expect(ways).toEqual(WAYS.filter((w) => ways.includes(w)));
        if (hasWays(face))
          expect(ways).toEqual(narrow ? ["as-large", "as-whole", "as-upright"] : ["as-large", "as-whole"]);
      }
    }
  });

  it.each(PHONES)("has the %s's rows in the same order in the computer's menus", (_, face) => {
    for (const state of states(face)) {
      const sheet = ids(placed("view", face, state, false));
      for (const at of ["menubar", "stage"] as const) {
        const menu = ids(placed(at, face, state, false).filter((g) => g.menu === "View")).filter((id) =>
          sheet.includes(id),
        );
        expect(menu).toEqual(sheet.filter((id) => menu.includes(id)));
      }
    }
  });

  it.each(PHONES)("says why whatever of the %s's a state forbids is grey, and forbids nothing else", (_, face) => {
    for (const [window, width, height] of WINDOWS) {
      page(width, height, window !== "wide");
      const narrow = window !== "wide";
      for (const state of states(face)) {
        const large = state.shown === "large";
        const across = large && state.upright && window === "stands";
        const turns = hasWays(face) && closeUpFacts(face, state.pose) !== null;
        held.lies = window === "stands" && turns && !across;
        const lid = hasWays(face) && !turns ? "Open lid first" : undefined;
        const why = new Map(
          placed("view", face, state, narrow, { pageTurn: { side: 90, sensor: false, times: 0 } }).flatMap((g) =>
            g.id === "shown-as"
              ? g.items.map((i) => [i.id, reasonOf({ items: [i] })] as const)
              : [[g.id, reasonOf(g)] as const],
          ),
        );
        const flat = window === "lies" ? "Upright window only" : undefined;
        const want: Record<string, string | undefined> = {
          "as-large": lid,
          "as-whole": undefined,
          "as-upright": lid ?? flat,
          immersive: undefined,
          size: large ? "Fills the screen" : undefined,
          look: large ? "Whole phone only" : undefined,
          "command-words": lid ?? flat ?? (large ? undefined : "Upright only"),
          "turn-with": lid ?? flat ?? (across ? "Upright is on" : undefined),
          "turn-round": lid ?? flat ?? (across ? "Upright is on" : undefined),
        };
        for (const [id, reason] of why) if (id in want) expect([id, reason]).toEqual([id, want[id]]);
      }
    }
  });

  it("ticks one way, the one in force", () => {
    const face = communicatorOf(barFace(128, 128, [], COVER));
    const on = (state: State) =>
      placed("view", face, state, true)
        .find((g) => g.id === "shown-as")
        ?.items.filter((i) => i.on === true)
        .map((i) => i.id);
    page(393, 700, true);
    expect(on({ pose: 0, shown: null, upright: true })).toEqual(["as-whole"]);
    expect(on({ pose: 1, shown: "whole", upright: true })).toEqual(["as-whole"]);
    expect(on({ pose: 1, shown: "large", upright: false })).toEqual(["as-large"]);
    expect(on({ pose: 1, shown: "large", upright: true })).toEqual(["as-upright"]);
    // nothing stands in a window that lies
    page(852, 343, true);
    expect(on({ pose: 1, shown: "large", upright: true })).toEqual(["as-large"]);
  });

  it("finds the screen and its keys alone by the words for a large display", () => {
    const face = communicatorOf(barFace(128, 128, [], COVER));
    const ways = placed("palette", face, { pose: 1, shown: "whole", upright: false }, true).find(
      (g) => g.id === "shown-as",
    );
    if (ways === undefined) throw new Error("the palette has no ways");
    const found = ways.items.filter((i) => paletteScore("large display", titleOf(ways, i), i.keywords ?? []) > 0);
    expect(found.map((i) => i.words)).toEqual(["Screen and keys"]);
  });

  it("turns the page by hand only while it doesn't follow the device, and says what the next press does", () => {
    const face = wideOf(barFace(128, 128, [], COVER));
    page(393, 700, true);
    held.lies = true;
    const state = { pose: 0, shown: "whole", upright: false } as const;
    const round = (sensor: boolean | null, times: 0 | 1 | 2 = 0) =>
      placed("view", face, state, true, { pageTurn: { side: 90, sensor, times } }).find((g) => g.id === "turn-round");
    expect(round(true)?.items[0]).toMatchObject({ disabled: true, hint: "Turn with my phone is on" });
    expect(round(false)?.items[0]?.disabled).toBeUndefined();
    expect(([0, 1, 2] as const).map((times) => round(false, times)?.items[0]?.words)).toEqual([
      "Turn the menus",
      "Turn the other way",
      "Turn the menus back",
    ]);
  });
});

describe("App", () => {
  it("has the same five tabs for every phone, by the same short names, the logs first under its ⋯", () => {
    const all = sectionsShown(false);
    expect(sheetTabs(all).map((s) => [s.id, s.short])).toEqual([
      ["actions", "Actions"],
      ["files", "Content"],
      ["config", "Config"],
      ["snapshots", "Snaps"],
      ["status", "Status"],
    ]);
    expect(sheetPages(all).map((s) => s.id)).toEqual(["keyboard", "logs"]);
    for (const [name, face] of PHONES)
      for (const state of states(face)) {
        const pages = placed("more", face, state, true).find((g) => g.id === "pages");
        expect(
          pages?.items.map((i) => i.words),
          name,
        ).toEqual(["Logs"]);
      }
  });
});
