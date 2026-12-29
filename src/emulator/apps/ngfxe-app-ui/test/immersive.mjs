// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `immersive` scene: the app's own full screen, on a tablet under a finger and on a computer, set on before the
// app starts (a phone's window has the browser's: `./bars.mjs`). The bars are away and the stage has the whole window;
// the arrow at the status bar's end brings them back into their rows and takes them away again, at one place, and nothing
// else does: they stay as they were left. A press still reaches a key, no key lies under a bar or a control, and Escape
// leaves the full screen with the bars back. On the demo core; the page is the harness's (e2e.mjs's `page`), the driving
// drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { centre, isDown, state } from "./drive.mjs";

const WINDOWS = {
  tablet: { width: 1024, height: 768, deviceScaleFactor: 2, mobile: true },
  computer: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
};

/** The bars, the stage, the arrow and what lies over a key or display of the phone. */
const FACTS = `(() => {
  const box = (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, r: r.right, b: r.bottom }; };
  const [bar, foot] = ["header", "footer"].map((e) => document.querySelector(e)).map((e) => e && box(e));
  const stage = box(document.querySelector("[data-stage-area]"));
  const arrow = document.querySelector("[data-bar-toggle]");
  const at = arrow && box(arrow);
  const mid = at && [(at.x + at.r) / 2, (at.y + at.b) / 2].map(Math.round);
  const over = [...document.querySelectorAll("header, footer, [data-bar-corner], [data-stage-corner] button")].map(box);
  const covered = [...document.querySelectorAll("[data-phone-keys] :is([data-key], [data-lcd], [data-sub-display])")].filter((k) => {
    const r = box(k);
    return r.r > r.x && over.some((o) => r.x < o.r - 0.5 && r.r > o.x + 0.5 && r.y < o.b - 0.5 && r.b > o.y + 0.5);
  });
  return {
    mode: document.querySelector("[data-immersive]")?.dataset.immersive ?? null,
    top: bar === null || bar.b <= 0.5 ? "away" : Math.round(bar.y),
    foot: foot === null || foot.y >= innerHeight - 0.5 ? "away" : Math.round(innerHeight - foot.b),
    // how far the stage is from the window's edges
    stage: [stage.x, stage.y, innerWidth - stage.r, innerHeight - stage.b].map(Math.round),
    arrow: mid,
    reached: mid !== null && arrow.contains(document.elementFromPoint(...mid)),
    covered: covered.map((k) => k.dataset.key ?? "the display"),
    // whatever says that it has the bars, or is marked so
    controls: [...document.querySelectorAll("button, [role=button]")].filter((e) =>
      e.matches("[data-bar-toggle]") || /\\bbars?\\b/i.test(e.getAttribute("aria-label") ?? e.textContent)).length,
  };
})()`;

export async function immersive({ page, url }) {
  const at = new URL(url);
  at.search = "?core=demo&still=1";
  const out = {};
  for (const [id, viewport] of Object.entries(WINDOWS)) {
    const { b, p, errors } = await page({
      at: at.href,
      viewport,
      preload: `try { localStorage.setItem("ngfxe.immersive", "on"); } catch {}`,
    });
    const press = async ({ x, y }, down) => {
      if (viewport.mobile)
        await p.send("Input.dispatchTouchEvent", {
          type: down ? "touchStart" : "touchEnd",
          touchPoints: down ? [{ x, y }] : [],
        });
      else
        await p.send("Input.dispatchMouseEvent", {
          type: down ? "mousePressed" : "mouseReleased",
          x,
          y,
          button: "left",
          clickCount: 1,
        });
    };
    const arrow = async () => {
      const [x, y] = (await p.eval(FACTS)).arrow;
      await press({ x, y }, true);
      await press({ x, y }, false);
      await sleep(700);
      return p.eval(FACTS);
    };
    try {
      await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
      await p.eval(`document.querySelector('button[aria-label="Start Demo phone"]').click()`);
      await until(async () => (await state(p)).phone?.state === "running" || null, 20000, "the phone running");
      await sleep(1500);
      const away = await p.eval(FACTS);
      const back = await arrow();
      await sleep(6000);
      const later = await p.eval(FACTS);
      const five = await centre(p, '[data-key="5"]');
      await press(five, true);
      const pressed = await until(async () => isDown(await state(p), "5") || null, 10000, "the 5 down");
      await press(five, false);
      const gone = await arrow();
      await p.eval(`document.activeElement?.blur()`);
      const escape = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
      await p.key(escape, true);
      await p.key(escape, false);
      await sleep(700);
      const left = await p.eval(FACTS);
      const near = (a, c, by = 1) => a.every((v, i) => Math.abs(v - c[i]) <= by);
      out[id] = {
        ok:
          away.mode === "on" &&
          away.top === "away" &&
          away.foot === "away" &&
          near(away.stage, [0, 0, 0, 0]) &&
          back.mode === "barred" &&
          back.top === 0 &&
          back.foot === 0 &&
          back.stage[1] > 0 &&
          back.stage[3] > 0 &&
          // the arrow keeps its place along the edge
          back.arrow[0] === away.arrow[0] &&
          near(back.arrow, away.arrow, 12) &&
          JSON.stringify(later) === JSON.stringify(back) &&
          pressed === true &&
          JSON.stringify(gone) === JSON.stringify(away) &&
          left.mode === null &&
          left.controls === 0 &&
          left.top === 0 &&
          left.foot === 0 &&
          [away, back].every((f) => f.reached && f.covered.length === 0 && f.controls === 1) &&
          errors.length === 0,
        away,
        back,
        later: JSON.stringify(later) === JSON.stringify(back) ? "as it was" : later,
        gone: JSON.stringify(gone) === JSON.stringify(away) ? "as it was" : gone,
        left,
        errors,
      };
    } finally {
      await b.close();
    }
  }
  return { ok: Object.values(out).every((w) => w.ok), ...out };
}
