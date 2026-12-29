// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `home-cards` scene: the phones on the start page's cards. Every one that has a picture stands up on its
// stage: higher than it is wide, in the stage's middle, as large as the stage allows less its inset, also a phone whose
// picture is wider than high. At a desktop's width and a phone's, and `wide` says how many pictures were.
//
// `shots`: a folder for a picture of the cards at each width.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { until } from "../../../../../tools/browser/cdp.mjs";

/** The room a card keeps round its phone, CSS pixels, and how tall the phone stands in a small copy of its picture
 *  (`@ngfxe/core`'s `CARD_HEIGHT`). */
const INSET = 3;
const COPY = 444;

/** Each card's phone: where its frame comes to lie on the stage, CSS pixels, by the picture's box, turn and size. */
const PHONES = `[...document.querySelectorAll("button [data-model-picture]")].map((stage) => {
  const img = stage.querySelector("img[data-frame]");
  if (img === null || !img.complete || img.naturalWidth === 0) return { id: stage.dataset.modelPicture, there: false };
  const [fx, fy, fw, fh] = img.dataset.frame.split(",").map(Number);
  const copy = new URL(img.currentSrc, location.href).pathname.includes("/card/") ? ${String(COPY)} / fh : 1;
  const to = new DOMMatrix(getComputedStyle(img).transform);
  const [w, h] = [img.offsetWidth, img.offsetHeight];
  const k = parseFloat(img.style.width) / (img.naturalWidth / copy);
  const s = stage.getBoundingClientRect();
  const at = (x, y) => {
    const p = to.transformPoint(new DOMPoint(x * k - w / 2, y * k - h / 2));
    return [parseFloat(img.style.left) + w / 2 + p.x, parseFloat(img.style.top) + h / 2 + p.y];
  };
  const [a, b] = [at(fx, fy), at(fx + fw, fy + fh)];
  return {
    id: stage.dataset.modelPicture,
    there: true,
    wide: fw > fh,
    left: Math.min(a[0], b[0]),
    top: Math.min(a[1], b[1]),
    width: Math.abs(a[0] - b[0]),
    height: Math.abs(a[1] - b[1]),
    stage: [s.width, s.height],
  };
})`;

const near = (a, b) => Math.abs(a - b) < 1;

/** Whether a card's phone stands as it should. */
const stands = ({ there, left, top, width, height, stage }) =>
  there &&
  height > width &&
  near(left + width / 2, stage[0] / 2) &&
  near(top + height / 2, stage[1] / 2) &&
  (near(height, stage[1] - 2 * INSET) || near(width, stage[0] - 2 * INSET)) &&
  height < stage[1] - 2 * INSET + 1 &&
  width < stage[0] - 2 * INSET + 1;

export async function homeCards({ page, shots }) {
  const out = {};
  let ok = true;
  for (const [width, height] of [
    [1440, 900],
    [393, 852],
  ]) {
    const { b, p, errors } = await page();
    try {
      await p.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
      // the pictures are asked for as their cards come into view: each card is passed once
      const phones = await until(
        async () => {
          await p.eval(`(async () => {
            for (const e of document.querySelectorAll("[data-model-picture]")) {
              e.scrollIntoView({ block: "center" });
              await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
            }
          })()`);
          const all = await p.eval(PHONES);
          return all.length > 0 && all.every((x) => x.there) ? all : null;
        },
        60000,
        "the cards' pictures",
      );
      if (shots) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `home-cards-${width}.png`), Buffer.from(data, "base64"));
      }
      const bad = phones.filter((x) => !stands(x));
      out[width] = { cards: phones.length, wide: phones.filter((x) => x.wide).map((x) => x.id), bad, errors };
      ok = ok && bad.length === 0 && errors.length === 0;
    } finally {
      await b.close();
    }
  }
  return { ok, ...out };
}
