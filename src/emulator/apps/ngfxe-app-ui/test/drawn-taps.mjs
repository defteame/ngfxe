// SPDX-License-Identifier: MPL-2.0
// Where the page takes a tap on the drawn phone, for e2e.mjs's `ui` and `phone-size` scenes, and what its scene of a
// photo's taps shares with that.
import { until } from "../../../../../tools/browser/cdp.mjs";

/** Page script: brings a point of the page into the window (scrolling the stage where the phone is larger); `at()`
 *  gives the point in client pixels and is asked again after a scroll. */
export const INTO_VIEW = `const intoView = (at) => {
  let [x, y] = at();
  const area = document.querySelector("[data-phone-scroll]");
  const a = area.getBoundingClientRect();
  if (x < a.left + 8 || y < a.top + 8 || x > a.right - 8 || y > a.bottom - 8) {
    area.scrollBy(x - (a.left + a.width / 2), y - (a.top + a.height / 2));
    [x, y] = at();
  }
  return [x, y];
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
