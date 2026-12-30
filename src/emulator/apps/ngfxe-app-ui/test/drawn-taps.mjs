// SPDX-License-Identifier: MPL-2.0
// Where the page takes a tap on the phone: on the drawn one, for e2e.mjs's `ui` and `phone-size` scenes, and on its
// photo, for `photo`.
import { readFileSync, readdirSync } from "node:fs";

import { until } from "../../../../../tools/browser/cdp.mjs";

/** Page script: brings a point of the page into the window (scrolling the stage where the phone is larger); `at()`
 *  gives the point in client pixels and is asked again after a scroll. */
const INTO_VIEW = `const intoView = (at) => {
  let [x, y] = at();
  const area = document.querySelector("[data-phone-scroll]");
  const a = area.getBoundingClientRect();
  if (x < a.left + 8 || y < a.top + 8 || x > a.right - 8 || y > a.bottom - 8) {
    area.scrollBy(x - (a.left + a.width / 2), y - (a.top + a.height / 2));
    [x, y] = at();
  }
  return [x, y];
};`;

/** Page script: what a point may find by the buttons that a photo's edge keys have beside the case, by the scene's
 *  places: `beside(item, names, x, y)`, `x` and `y` the scene's. What a pointer has of such a key is its button's reach,
 *  wider than the key in the picture; the presenter has the key's own box too. Inside a reach by a pixel that is its key
 *  alone, at an end of one or in a key's box any key there or none, and at every other point nothing. */
const BESIDE = `const beside = (item, names, x, y) => {
  const inside = (b, by) => x >= b.x + by && y >= b.y + by && x <= b.x + b.w - by && y <= b.y + b.h - by;
  const edge = item.places.filter((q) => "key" in q && q.pill);
  const sure = edge.find((q) => inside(q.shape.rect, 1));
  if (sure) return [names[sure.key]];
  return [null, ...edge.filter((q) => inside(q.shape.rect, -1) || inside(q.pill.own, 0)).map((q) => names[q.key])];
};`;

/** Waits until the toasts are gone (an import's, a notice's): a toast covers the stage while it shows. */
export async function toastsGone(p) {
  await until(() => p.eval(`document.querySelector("[data-sonner-toast]") === null`), 15000, "the toasts gone");
}

/** The drawn phone's keys as the browser hit-tests them and as the Generic presenter places them
 *  (`window.__ngfxe.scene()`): each key's element within half a pixel of its shape's box, an edge key's what a pointer has
 *  of its button beside the case; and at every point of a grid over that box both find the same key or neither, but for
 *  the points past the edge of the window or of what scrolls the phone, which no finger reaches: of a button two fifths
 *  are inside at least. At the screen's middle neither finds one. */
export async function genericTaps(p) {
  await toastsGone(p);
  return p.eval(`(() => {
    ${INTO_VIEW}
    const s = window.__ngfxe.scene();
    const names = window.__ngfxe.state().phone?.names ?? [];
    if (!s || s.scene.items.length === 0) return { ok: false, error: "no scene" };
    const item = s.scene.items[s.scene.anchor];
    const origin = () => {
      const r = document.querySelector("[data-phone-keys]").getBoundingClientRect();
      return [r.left, r.top];
    };
    const found = (x, y) => {
      const [cx, cy] = intoView(() => {
        const [ox, oy] = origin();
        return [ox + x, oy + y];
      });
      const a = document.querySelector("[data-phone-scroll]").getBoundingClientRect();
      const [left, top] = [Math.max(a.left, 0), Math.max(a.top, 0)];
      if (cx < left || cy < top || cx >= Math.min(a.right, innerWidth) || cy >= Math.min(a.bottom, innerHeight)) return null;
      const dom = document.elementFromPoint(cx, cy)?.closest("[data-key]")?.dataset.key ?? null;
      const h = window.__ngfxe.hit(cx, cy);
      return { dom, hit: h && "key" in h ? names[h.key] : null };
    };
    const elementOf = (name, pill) => {
      const e = document.querySelector((pill ? "[data-pill]" : "[data-phone-keys]") + " [data-key=" + JSON.stringify(name) + "]");
      const r = e?.getBoundingClientRect();
      if (!r || !pill) return r;
      const [top, right, bottom, left] = getComputedStyle(e).getPropertyValue("--reach").split(" ").map(parseFloat);
      return new DOMRect(r.left + left, r.top + top, r.width - left - right, r.height - top - bottom);
    };
    const boxOf = (shape) => {
      if ("rect" in shape) return shape.rect;
      if ("ellipse" in shape) return shape.ellipse;
      const xs = shape.polygon.map((q) => q[0]);
      const ys = shape.polygon.map((q) => q[1]);
      return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    };
    const wrong = [];
    let keys = 0;
    let points = 0;
    for (const place of item.places) {
      if (!("key" in place)) continue;
      keys++;
      const name = names[place.key];
      const { x, y, w, h } = boxOf(place.shape);
      found(x + w / 2, y + h / 2);
      const [ox, oy] = origin();
      const r = elementOf(name, place.pill);
      const off = r
        ? Math.max(Math.abs(r.left - ox - x), Math.abs(r.top - oy - y), Math.abs(r.width - w), Math.abs(r.height - h))
        : Infinity;
      if (!(off <= 0.5)) wrong.push({ key: name, box: [x, y, w, h], laid: r ? [r.left - ox, r.top - oy, r.width, r.height] : null });
      let mine = 0;
      // the browser finds an element up to a pixel before its edge, and lays it out in steps of 1/64 px
      const at = (n, long) => 1.25 + ((long - 2.5) * n) / 4;
      for (let i = 0; i <= 4; i++) {
        for (let j = 0; j <= 4; j++) {
          const f = found(x + at(i, w), y + at(j, h));
          if (f === null) continue;
          points++;
          if (f.dom === name) mine++;
          if ((f.dom === name) !== (f.hit === name)) wrong.push({ key: name, at: [x + at(i, w), y + at(j, h)], ...f });
        }
      }
      if (mine < (place.pill ? 10 : 5)) wrong.push({ key: name, mine });
    }
    const screen = item.screens[0];
    if (screen) {
      const f = found(...screen.centre);
      if (f?.dom !== null || f.hit !== null) wrong.push({ screen: screen.centre, ...f });
    }
    return { ok: keys > 0 && wrong.length === 0, keys, points, wrong: wrong.slice(0, 8) };
  })()`);
}

/** The shown photo view's tap cases in the browser: `@ngfxe/core`'s generated `skin-cases/` (what the skin crate's
 *  hit test finds at each point) found by the browser where the page laid the picture out (the element under each
 *  point) and by the presenter (`window.__ngfxe.hit`), once the toasts are gone; a point off every key may be at an edge
 *  key's button (`BESIDE`). A point outside the window is scrolled into it first. */
export async function photoTaps(p) {
  const dir = new URL("../../../libs/app/ngfxe-core/src/generated/skin-cases/", import.meta.url);
  const faces = readdirSync(dir).flatMap((f) => JSON.parse(readFileSync(new URL(f, dir), "utf8")).faces ?? []);
  await toastsGone(p);
  const shown = await p.eval("window.__ngfxe.scene()");
  const view = shown?.scene.items[shown.scene.anchor]?.view;
  const [c, names] =
    faces
      .flatMap((f) => f.cases.map((x) => [x, f.face.names]))
      .find(([x]) => x.skin === shown?.skin && x.view === view) ?? [];
  if (!c) return { ok: false, error: `no tap cases for ${shown?.skin} ${view}` };
  const r = await p.eval(`(() => {
    ${INTO_VIEW}
    ${BESIDE}
    const points = ${JSON.stringify(c.points)};
    const names = ${JSON.stringify(names)};
    const page = window.__ngfxe.state().phone?.names ?? [];
    const svg = document.querySelector("[data-phone-keys] svg[viewBox]");
    const [vx, vy, vw, vh] = svg.getAttribute("viewBox").split(" ").map(Number);
    const item = window.__ngfxe.scene().scene.items[window.__ngfxe.scene().scene.anchor];
    const [x0, y0, x1, y1] = item.picture.src;
    const wrong = [];
    for (const pt of points) {
      const want = pt.key === undefined ? null : names[pt.key];
      // the browser: the picture's point where the page laid the picture out
      const [bx, by] = intoView(() => {
        const box = svg.getBoundingClientRect();
        return [box.left + ((pt.at[0] - vx) * box.width) / vw, box.top + ((pt.at[1] - vy) * box.height) / vh];
      });
      const dom = document.elementFromPoint(bx, by)?.closest("[data-key]")?.dataset.key ?? null;
      // the presenter: the same point in its scene
      const s = window.__ngfxe.scene();
      const sx = s.origin[0] + item.body.x + ((pt.at[0] - x0) * item.body.w) / (x1 - x0);
      const sy = s.origin[1] + item.body.y + ((pt.at[1] - y0) * item.body.h) / (y1 - y0);
      const h = window.__ngfxe.hit(sx, sy);
      const mine = h && "key" in h ? page[h.key] : null;
      const right = want === null ? beside(item, page, sx - s.origin[0], sy - s.origin[1]) : [want];
      if (!right.includes(dom) || !right.includes(mine)) wrong.push({ at: pt.at, want: right, dom, mine });
    }
    return { points: points.length, same_names: JSON.stringify(page) === JSON.stringify(names), wrong: wrong.slice(0, 8) };
  })()`);
  return { ok: r.points > 0 && r.same_names && r.wrong.length === 0, skin: shown.skin, view, ...r };
}
