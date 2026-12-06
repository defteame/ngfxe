// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `immersive` scene: on a phone's window (the phone's shell: no top bar, one bar under the stage with its
// meters and controls), the immersive view set on before the app starts. The bar goes and the stage fills the window;
// the handle brings the bar back over it (the phone keeps its size, nothing on the stage under the controls) and away
// again; a finger still presses a key; no key lies under a control. The page and the phone's size are the harness's
// (`h`: e2e.mjs's `page`, `sized`, `sizedWhen`, `tap`); the driving is drive.mjs's.
import { until } from "../../../../../tools/browser/cdp.mjs";
import { centre, isDown, powerOn, state } from "./drive.mjs";

export async function immersive({ page, sized, sizedWhen, tap }) {
  const portrait = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };
  // the immersive view on in this browser before the app starts (as an installed app on a phone has it)
  const { b, p, errors } = await page({
    viewport: portrait,
    preload: `try { localStorage.setItem("ngfxe.immersive", "on"); } catch {}`,
  });
  try {
    await powerOn(p);
    await sizedWhen(p, (z) => z.fit !== null, "the stage measured");
    const facts = () =>
      p.eval(`(() => {
        const root = document.querySelector("[data-immersive]");
        // the top bar (none in the phone's shell) and the status line
        const bar = document.querySelector("header")?.getBoundingClientRect() ?? null;
        const foot = document.querySelector("footer")?.getBoundingClientRect() ?? null;
        const area = document.querySelector("[data-stage-area]").getBoundingClientRect();
        // the controls: the phone's in its bar (the desktop's at its bar's end where its shell is the desktop's)
        const els = [...document.querySelectorAll("[data-phone-controls], [data-size-control], [data-status-bar-end] [data-stage-view]")]
          .filter((e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; });
        const controls = els.map((e) => e.getBoundingClientRect());
        return {
          mode: root?.dataset.immersive ?? null,
          bar_away: bar === null || bar.bottom <= 0.5,
          foot_away: foot === null || foot.top >= innerHeight - 0.5,
          stage: [Math.round(area.width), Math.round(area.height)],
          window: [innerWidth, innerHeight],
          handle: !!document.querySelector("[data-bars-handle]"),
          controls: controls.length,
          // the controls in the bar or above it, and their bottom (none: away with it)
          corner_clear: foot === null || els.every((e) => e.closest("[data-bars=bottom]") !== null || e.getBoundingClientRect().bottom <= foot.top + 0.5),
          corner_bottom: controls.length === 0 ? null : Math.round(Math.max(...controls.map((r) => r.bottom))),
        };
      })()`);
    const away = await facts();
    const z = await sized(p);
    // the bars brought back by the handle, over the stage (the phone keeps its size), then away again
    await tap(p, await centre(p, "[data-bars-handle]"));
    const back = await until(
      async () => {
        const f = await facts();
        return f.mode === "peek" && !f.foot_away && f.controls > 0 && f.corner_clear ? f : null;
      },
      5000,
      "the bars back",
    );
    const scaleAtPeek = (await sized(p)).scale;
    const gone = await until(
      async () => {
        const f = await facts();
        return f.mode === "on" && f.bar_away && f.foot_away && f.corner_bottom === away.corner_bottom ? f : null;
      },
      10000,
      "the bars away again",
    );
    // a key still pressed by a finger in the immersive view, and no key under a control
    const five = await centre(p, '[data-key="5"]');
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: five.x, y: five.y }] });
    const pressed = await until(
      async () => {
        const s = await state(p);
        return s && isDown(s, "5") ? s : null;
      },
      10000,
      "the 5 down",
    );
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    const afterKey = await facts();
    const under = await p.eval(`(() => {
      const sc = window.__ngfxe.scene();
      const boxes = [...document.querySelectorAll("[data-phone-controls], [data-size-control], [data-status-bar-end] [data-stage-view], [data-bars-handle]")]
        .map((e) => e.getBoundingClientRect());
      const a = sc.scene.items[sc.scene.anchor];
      const box = (sh) => sh.rect ?? sh.ellipse ?? (() => {
        const xs = sh.polygon.map((q) => q[0]), ys = sh.polygon.map((q) => q[1]);
        return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
      })();
      return a.places.filter((pl) => "key" in pl).filter((pl) => {
        const k = box(pl.shape);
        const x = sc.origin[0] + k.x, y = sc.origin[1] + k.y;
        return boxes.some((r) => x < r.right && x + k.w > r.left && y < r.bottom && y + k.h > r.top);
      }).length;
    })()`);
    return {
      ok:
        away.mode === "on" &&
        away.bar_away &&
        away.foot_away &&
        away.handle &&
        // the stage the whole window (no safe areas emulated here)
        away.stage[1] >= portrait.height - 2 &&
        back.mode === "peek" &&
        !back.foot_away &&
        back.corner_clear &&
        // the controls back with the bar and away with it
        (away.corner_bottom === null ? back.controls > 0 : back.corner_bottom < away.corner_bottom) &&
        scaleAtPeek === z.scale &&
        gone.mode === "on" &&
        gone.corner_bottom === away.corner_bottom &&
        !!pressed &&
        afterKey.mode === "on" &&
        under === 0 &&
        errors.length === 0,
      fit: z.fit,
      away,
      back,
      gone,
      keys_under: under,
      errors,
    };
  } finally {
    await b.close();
  }
}
