// SPDX-License-Identifier: MPL-2.0
// Tests of `./visual-checks.mjs`:
// - the ring rule's reach (`ringReach`): how far a control's focus ring stands outside its box, read from its classes
//   (Tailwind widths and offsets, or the ring tokens: `outline-(length:--focus-width)`,
//   `outline-offset-(--focus-offset)`, `--focus-offset-inset`) where the control stands; a ring drawn inside (a
//   negative offset) has none;
// - the bar rule's geometry (`barOverlaps`): overlapping status bar items, each named with both; items side by side or
//   touching within half a pixel pass; an item past the bar's start or end, or over what joins its end, fails; the copy
//   the page's script carries (`VISUAL_CHECKS`) gives the same findings standing alone;
// - the double rule's test (`ringBeside`): a ring off a control's own line (a gap, or touching it) is two lines; one
//   over the line (an offset of minus its width or more), or on a control with no line, is one;
// - WCAG contrast (`contrastRatio`), which the contrast and boundary rules read;
// - the edge rule's sides (`sideEdges`): a text in sight against the window's edge is found; a span past its line's
//   ellipsis, hidden by its line, is not.
// - the ring-gap rule (`ringGap`): a field's edge with a ring 2 px outside it is two lines, as is a ring against it in
//   another colour; a ring inside, a ring of the edge's colour, a control with no edge or no ring, a ring apart from a
//   control filled to its edge, one;
// - the hover-step rule (`hoverStep`): a fill's step under the tokens' band or over it, a hover that changes nothing,
//   and an edge's faint change are found; a fill's step in the band and an edge's or words' clear change are not.
import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

import {
  barOverlaps,
  contrastRatio,
  HOVER,
  hoverStep,
  ringBeside,
  ringGap,
  ringReach,
  sideEdges,
  VISUAL_CHECKS,
} from "./visual-checks.mjs";

/** Ring tokens that stand a ring 2 px outside (`--focus-width` past `--focus-offset`, `--focus-offset-inset` inside);
 *  the kit's themes lay it on a control's edge instead (`--focus-offset` -1 px), a ring with no reach to cut. */
const KIT = { "--focus-width": "2px", "--focus-offset": "2px", "--focus-offset-inset": "-2px" };
const tokens = (t) => (name) => t[name] ?? "";

test("a ring of Tailwind's numbers: its width past its offset, a ring's width, none inside", () => {
  const kit = tokens(KIT);
  assert.equal(ringReach("focus-visible:outline-2 focus-visible:outline-offset-2", kit), 4);
  assert.equal(ringReach("focus-visible:outline-solid focus-visible:outline-ring", kit), 1);
  assert.equal(ringReach("focus-visible:ring-2", kit), 2);
  assert.equal(ringReach("focus-visible:ring-[3px]", kit), 3);
  assert.equal(ringReach("focus-visible:outline-2 focus-visible:-outline-offset-2", kit), null);
  assert.equal(ringReach("group-focus-visible:outline-2 group-focus-visible:-outline-offset-2", kit), null);
  assert.equal(ringReach("outline-none", kit), 0);
});

test("a ring of the tokens: their values where the control stands, the same reach as the numbers'", () => {
  const kit = tokens(KIT);
  const outside = "focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset)";
  const inside = "focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset-inset)";
  assert.equal(ringReach(outside, kit), 4);
  assert.equal(ringReach(inside, kit), null);
  assert.equal(ringReach(`group-${inside.replaceAll(" focus", " group-focus")}`, kit), null);
  assert.equal(ringReach("focus-visible:ring-(length:--focus-width)", kit), 2);
  // read, not assumed: other values, another reach
  const wide = tokens({ "--focus-width": "3px", "--focus-offset": "1.5px" });
  assert.equal(ringReach(outside, wide), 4.5);
  // a token the page does not set: no length (0), as a width of none
  assert.equal(ringReach(outside, tokens({})), 0);
});

/** A box of the bar's row (`left` to `right`, 6 to 26 px down). */
const at = (left, right, top = 6, bottom = 26) => ({ left, top, right, bottom });

/** The bar at 1024: its own box, 12 px in from each side. */
const BAR = { left: 12, right: 1012 };

test("a state word drawn past its hint over the meter after it: the overlap named with both items", () => {
  const items = [
    { name: "Running", box: at(28, 86) },
    { name: "DSP: HLE", box: at(80, 128) },
    { name: "Speed: 100 %", box: at(130, 190) },
  ];
  assert.deepEqual(barOverlaps(items, BAR), [{ item: 0, detail: '"Running" drawn over "DSP: HLE" by 6 × 20 px' }]);
});

test("items side by side, or touching within half a pixel, overlap none", () => {
  const items = [
    { name: "Running", box: at(28, 80) },
    { name: "DSP: HLE", box: at(80.4, 128) },
    { name: "Speed: 100 %", box: at(132, 190) },
    { name: "Diagnostics on", box: at(900, 1012) },
  ];
  assert.deepEqual(barOverlaps(items, BAR), []);
});

test("an item past the bar's end or its start, or over what joins its end, is said so", () => {
  const items = [
    { name: "Running", box: at(9, 60) },
    { name: "00:00:03", box: at(960, 1020) },
  ];
  assert.deepEqual(barOverlaps(items, BAR, at(1000, 1180)), [
    { item: 0, detail: `"Running" drawn 3 px past the bar's start` },
    { item: 1, detail: `"00:00:03" drawn 8 px past the bar's end` },
    { item: 1, detail: `"00:00:03" drawn over what joins the bar's end by 20 × 20 px` },
  ]);
});

test("each overlap of a row said once, by the earlier item", () => {
  const items = [
    { name: "a", box: at(10, 60) },
    { name: "b", box: at(50, 100) },
    { name: "c", box: at(90, 140) },
  ];
  assert.deepEqual(
    barOverlaps(items, { left: 0, right: 200 }).map((f) => [f.item, f.detail]),
    [
      [0, '"a" drawn over "b" by 10 × 20 px'],
      [1, '"b" drawn over "c" by 10 × 20 px'],
    ],
  );
});

test("the page's script carries the bar rule's geometry, standing alone", () => {
  assert.match(VISUAL_CHECKS, /function barOverlaps\(/);
  // its source run alone, with nothing of this module's around it: the same findings
  const alone = runInNewContext(`(${barOverlaps.toString()})`);
  const items = [
    { name: "Running", box: at(28, 86) },
    { name: "DSP: HLE", box: at(80, 128) },
  ];
  assert.deepEqual(JSON.parse(JSON.stringify(alone(items, BAR))), barOverlaps(items, BAR));
});

test("the contrast ratio: WCAG's, either way round, standing alone in the page's script", () => {
  const near = (a, b) => assert.ok(Math.abs(a - b) < 0.01, `${a} is not ${b}`);
  near(contrastRatio([0, 0, 0], [255, 255, 255]), 21);
  near(contrastRatio([255, 255, 255], [0, 0, 0]), 21);
  near(contrastRatio([128, 128, 128], [128, 128, 128]), 1);
  // the lightest grey with 4.5:1 on white, and the one just under it
  near(contrastRatio([118, 118, 118], [255, 255, 255]), 4.54);
  assert.ok(contrastRatio([119, 119, 119], [255, 255, 255]) < 4.5);
  assert.match(VISUAL_CHECKS, /function contrastRatio\(/);
  const alone = runInNewContext(`(${contrastRatio.toString()})`);
  near(alone([0, 0, 0], [255, 255, 255]), 21);
});

test("the edge rule: a text in sight against the window's edge is found, a span hidden past its line's ellipsis not", () => {
  // a phone row's meta at 430 px: its line cut to an ellipsis 16 px in from the window's right edge, the words past it
  // hidden by the line
  const line = { left: 64, right: 398 };
  assert.equal(sideEdges({ left: 401, right: 475 }, [line], 430), null);
  assert.deepEqual(sideEdges({ left: 300, right: 475 }, [line], 430), []);
  // in sight at the window's edge, the same words with no line round them, or a line that runs there itself
  assert.deepEqual(sideEdges({ left: 401, right: 429.5 }, [], 430), ["right"]);
  assert.deepEqual(sideEdges({ left: 401, right: 475 }, [], 430), ["right (cut)"]);
  assert.deepEqual(sideEdges({ left: 401, right: 475 }, [{ left: 0, right: 430 }], 430), ["right"]);
  assert.deepEqual(sideEdges({ left: -4, right: 40 }, [], 430), ["left (cut)"]);
  // the page's script carries it, the same findings standing alone
  assert.match(VISUAL_CHECKS, /function sideEdges\(/);
  const alone = runInNewContext(`(${sideEdges.toString()})`);
  assert.equal(alone({ left: 401, right: 475 }, [line], 430), null);
  assert.deepEqual(JSON.parse(JSON.stringify(alone({ left: 401, right: 475 }, [], 430))), ["right (cut)"]);
});

test("a focus ring beside a control's own line is two lines; over it, or with no line, one", () => {
  // the old way: 2 px apart from a field's 1 px edge, or touching it
  assert.equal(ringBeside(2, 1), true);
  assert.equal(ringBeside(0, 1), true);
  // the kit's way: on the edge, a pixel over the 1 px line; inside a row
  assert.equal(ringBeside(-1, 1), false);
  assert.equal(ringBeside(-2, 1), false);
  // a 2 px line the ring covers half of still shows beside it
  assert.equal(ringBeside(-1, 2), true);
  // no line of its own: one line wherever the ring stands
  assert.equal(ringBeside(2, 0), false);
  // at 1.5x the offset is drawn on a whole device pixel (-0.67 px): half a device pixel of the line left is no line
  assert.equal(ringBeside(-2 / 3, 1, 1.5), false);
  assert.equal(ringBeside(2, 2 / 3, 1.5), true);
});

/** A computed style's outline and borders, as `getComputedStyle` gives them. */
const focused = ({
  offset = "2px",
  style = "solid",
  width = "2px",
  ring = "rgb(59, 130, 246)",
  edge = "1px",
  edgeColour = "rgb(160, 160, 160)",
} = {}) => ({
  outlineStyle: style,
  outlineWidth: width,
  outlineOffset: offset,
  outlineColor: ring,
  ...Object.fromEntries(
    ["Top", "Right", "Bottom", "Left"].flatMap((k) => [
      [`border${k}Width`, edge],
      [`border${k}Color`, edgeColour],
    ]),
  ),
});
/** `rgb(r, g, b)` and `rgba(r, g, b, a)` read back, as the page's canvas does. */
const rgba = (c) => {
  const [r, g, b, a = 1] = /\(([^)]*)\)/.exec(c)[1].split(",").map(Number);
  return [r, g, b, a];
};

test("ring-gap: an edge and a ring 2 px outside it are two lines, as is a ring against it in another colour", () => {
  assert.equal(ringGap(focused(), rgba), "its edge and a ring 2 px outside it: two lines");
  assert.equal(
    ringGap(focused({ offset: "0px" }), rgba),
    "its edge and a ring against it in another colour: two lines",
  );
});

test("ring-gap: a ring apart from a control filled to its edge is one line", () => {
  const filled = { ...focused({ edgeColour: "rgb(59, 130, 246)" }), backgroundColor: "rgb(59, 130, 246)" };
  assert.equal(ringGap(filled, rgba), null);
  const edgedFill = { ...focused(), backgroundColor: "rgb(59, 130, 246)" };
  assert.equal(ringGap(edgedFill, rgba), "its edge and a ring 2 px outside it: two lines");
});

test("ring-gap: a ring apart from a filled control (a chosen check, a switch on, a thumb) is one line", () => {
  // its edge another colour than its fill, its ring 2 px apart: as a primary button's
  const chosen = { ...focused(), backgroundColor: "rgb(59, 130, 246)" };
  assert.equal(ringGap(chosen, rgba, true), null);
  assert.equal(ringGap(chosen, rgba), "its edge and a ring 2 px outside it: two lines");
  // a ring against its edge in another colour still two lines, filled or not
  assert.equal(
    ringGap(focused({ offset: "0px" }), rgba, true),
    "its edge and a ring against it in another colour: two lines",
  );
});

test("ring-gap: a ring inside, of the edge's colour, with no edge or with none drawn is one line", () => {
  assert.equal(ringGap(focused({ offset: "-2px" }), rgba), null);
  assert.equal(ringGap(focused({ offset: "0px", edgeColour: "rgb(59, 130, 246)" }), rgba), null);
  assert.equal(ringGap(focused({ edge: "0px" }), rgba), null);
  assert.equal(ringGap(focused({ edgeColour: "rgba(0, 0, 0, 0)" }), rgba), null);
  assert.equal(ringGap(focused({ style: "none" }), rgba), null);
});

/** A 20 × 10 clip of one grey, its middle 10 × 4 (the control) another where `inner` says, its edge another where
 *  `edge` says. */
function clip(ground, inner = ground, edge = inner) {
  const px = Buffer.alloc(20 * 10 * 4);
  for (let y = 0; y < 10; y++)
    for (let x = 0; x < 20; x++) {
      const inBox = x >= 5 && x < 15 && y >= 3 && y < 7;
      const onEdge = inBox && (x === 5 || x === 14 || y === 3 || y === 6);
      const g = !inBox ? ground : onEdge ? edge : inner;
      px.set([g, g, g, 255], (y * 20 + x) * 4);
    }
  return { w: 20, h: 10, px };
}
const BOX = { x: 5, y: 3, w: 10, h: 4 };

test("hover-step: a fill's step under the band, over it, and a hover that changes nothing are found", () => {
  // sRGB 51 → 56: about 1.08:1; 51 → 68: about 1.3:1
  assert.match(hoverStep(clip(40, 51), clip(40, 56), BOX), /its fill steps 1\.\d+:1 under the pointer, under 1\.12:1/);
  assert.match(hoverStep(clip(40, 51), clip(40, 68), BOX), /its fill steps 1\.\d+:1 under the pointer, over 1\.18:1/);
  assert.equal(hoverStep(clip(40, 51), clip(40, 51), BOX), "nothing changes under the pointer");
});

test("hover-step: a fill's step within the tokens' band passes", () => {
  // sRGB 51 → 60: about 1.15:1; the band is the tokens' hover steps', 1.12 to 1.18:1
  assert.equal(hoverStep(clip(40, 51), clip(40, 60), BOX), null);
  assert.deepEqual([HOVER.least, HOVER.most], [1.12, 1.18]);
});

test("hover-step: a line's change (a splitter's) is its edge's, never a fill's step", () => {
  // a 1 px line from grey 51 to 200 under the pointer: past the band as a fill, clear as an edge
  const line = { x: 5, y: 3, w: 10, h: 1 };
  assert.equal(hoverStep(clip(40, 51), clip(40, 200), line), null);
  assert.match(hoverStep(clip(40, 51), clip(40, 56), line), /only its edge or words change under the pointer/);
});

test("hover-step: an edge's clear change passes and its faint change is found", () => {
  // the edge only (the box's outer pixels, under a quarter of it is not: 24 of 40): its words or edge
  const wide = { x: 0, y: 0, w: 20, h: 10 };
  assert.equal(hoverStep(clip(40, 51, 120), clip(40, 51, 200), wide), null);
  assert.match(
    hoverStep(clip(40, 51, 120), clip(40, 51, 126), wide),
    /only its edge or words change under the pointer \(12 % of it\)/,
  );
});
