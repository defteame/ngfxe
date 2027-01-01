// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `phone-size-control` scene: on a phone's window (the phone's shell), the size in the View sheet opened by
// the View button at the stage's foot (a stepper, *Screen size*: its steps at its ends, Fit and the real size between);
// a finger's steps; two fingers on two keys; a pinch that lays the phone out once, at the step it reached; Ctrl with
// the wheel; the size kept per orientation. The page and the phone's size are the harness's (e2e.mjs's `page`, `sized`,
// `sizedWhen`, `tap`); the driving is drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { centre, isDown, powerOn, state } from "./drive.mjs";
import { pinchedBy, pinchStepOf } from "./touch.mjs";

export async function phoneSizeControl({ page, sized, sizedWhen, tap }) {
  const portrait = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };
  const { b, p, errors } = await page({ viewport: portrait });
  try {
    await powerOn(p);
    const start = await sizedWhen(p, (z) => z.fit !== null, "the stage measured");
    // Fit: shown `times` the display's own pixels, drawn at the scale `drawn` (between two crisp ones, the larger); the
    // whole scale a step smaller than it, and a step larger
    const { drawn, times } = start;
    const [less, more] = [Math.ceil(times) - 1, Math.min(8, Math.floor(times) + 1)];
    // between two scales Fit is a step of its own on the way
    const between = Number.isInteger(times) ? 0 : 1;
    // the View sheet opened at the stage's foot: its size a stepper, a group named Screen size, inside the window and
    // the sheet, each part 44 px under a finger (its box and hit area)
    const size = '[data-view-sheet] [data-sheet-row="size"]';
    const openSheet = async () => {
      await tap(p, await centre(p, "[data-phone-controls] [data-stage-view]"));
      await until(() => p.eval(`!!document.querySelector(${JSON.stringify(size)}) || null`), 5000, "the View sheet");
      await sleep(400);
    };
    const closeSheet = async () => {
      const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
      await p.key(esc, true);
      await p.key(esc, false);
      await until(() => p.eval(`!document.querySelector("[data-view-sheet]")`), 5000, "the View sheet closed");
    };
    const part = (item) => centre(p, `${size} [data-item="${item}"]`);
    await openSheet();
    const control = await p.eval(`(() => {
      const g = document.querySelector(${JSON.stringify(size + ' [role="group"]')});
      if (!g) return null;
      const b = g.getBoundingClientRect();
      const sheet = document.querySelector("[data-view-sheet]").getBoundingClientRect();
      const parts = [...g.querySelectorAll("button")].map((x) => {
        const r = x.getBoundingClientRect();
        const hit = -Math.min(0, parseFloat(getComputedStyle(x, "::after").top) || 0);
        return {
          item: x.dataset.item,
          name: x.getAttribute("aria-label"),
          disabled: x.disabled || x.getAttribute("aria-disabled") === "true",
          pressed: x.getAttribute("aria-checked"),
          h: r.height + 2 * hit,
          w: r.width + 2 * hit,
        };
      });
      const label = g.getAttribute("aria-labelledby");
      return {
        role: g.getAttribute("role"),
        name: label ? (document.getElementById(label)?.textContent ?? null) : g.getAttribute("aria-label"),
        parts,
        inside: b.left >= 0 && b.right <= innerWidth && b.top >= 0 && b.bottom <= innerHeight,
        in_sheet: b.top >= sheet.top && b.bottom <= sheet.bottom,
      };
    })()`);
    // a step larger and two smaller, by a finger at the stepper's ends
    await tap(p, await part("size-more"));
    const larger = await sizedWhen(p, (z) => z.scale === more && z.size !== "fit", "a step larger");
    await tap(p, await part("size-less"));
    await tap(p, await part("size-less"));
    const two = more - 2 + between;
    const smaller = await sizedWhen(p, (z) => z.scale === two && z.size === String(two), "two steps smaller");
    // its choices: Fit, the real size (none for the drawn phone); 44 px
    const menu = await p.eval(`(() => {
      const items = [...document.querySelectorAll(${JSON.stringify(size + ' [role="group"] button')})].filter(
        (x) => x.dataset.item !== "size-less" && x.dataset.item !== "size-more",
      );
      return {
        items: items.map((i) => i.getAttribute("aria-label")),
        real_disabled: items.find((i) => i.dataset.item === "real")?.disabled === true,
        least: Math.round(
          Math.min(
            ...items.map(
              (i) => i.getBoundingClientRect().height - 2 * Math.min(0, parseFloat(getComputedStyle(i, "::after").top) || 0),
            ),
          ),
        ),
        inside: items.every((i) => {
          const b = i.getBoundingClientRect();
          return b.left >= 0 && b.top >= 0 && b.right <= innerWidth && b.bottom <= innerHeight;
        }),
      };
    })()`);
    await tap(p, await part("fit"));
    const back = await sizedWhen(p, (z) => z.size === "fit" && z.scale === drawn, "Fit again");
    await closeSheet();
    // two fingers on two keys, the drawn 5 and 9: each holds its own, and the size takes no step
    const five = await centre(p, '[data-key="5"]');
    const nine = await centre(p, '[data-key="9"]');
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: five.x, y: five.y, id: 0 }] });
    await p.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [
        { x: five.x, y: five.y, id: 0 },
        { x: nine.x, y: nine.y, id: 1 },
      ],
    });
    const twoKeys = await until(
      async () => {
        const s = await state(p);
        return s && isDown(s, "5") && isDown(s, "9") ? s : null;
      },
      10000,
      "the 5 and the 9 down under two fingers",
    );
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    const twoKeysUp = await until(
      async () => {
        const s = await state(p);
        return s && s.phone.keys_down.length === 0 ? s : null;
      },
      10000,
      "both keys let go",
    );
    // two fingers: the first on the drawn 5 presses it, the second (off the keys) presses nothing and lets the 5 go;
    // pinched, the phone follows the fingers as it stands, and lifted it is laid out at the step they reached (never a
    // free size); pinched again, spread back to the fit
    const finger = (x, id) => ({ x, y: five.y, id });
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [finger(five.x, 0)] });
    const pressed = await until(
      async () => {
        const s = await state(p);
        return s && isDown(s, "5") ? s : null;
      },
      10000,
      "the 5 down under the first finger",
    );
    const wide = Math.min(170, portrait.width - five.x - 10);
    const offKeys = await p.eval(`!document.elementFromPoint(${five.x + wide}, ${five.y})?.closest("[data-key]")`);
    await p.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [finger(five.x, 0), finger(five.x + wide, 1)],
    });
    const letGo = await until(
      async () => {
        const s = await state(p);
        return s && s.phone.keys_down.length === 0 ? s : null;
      },
      10000,
      "no key down once the second finger is down",
    );
    const steps = [];
    const glide = async (from, to) => {
      for (let i = 1; i <= 12; i++) {
        const d = from + ((to - from) * i) / 12;
        await p.send("Input.dispatchTouchEvent", {
          type: "touchMove",
          touchPoints: [finger(five.x, 0), finger(five.x + d, 1)],
        });
        await sleep(30);
        steps.push((await sized(p)).scale);
      }
    };
    // pinched to 0.6 of the distance and lifted: the step 0.6 of the fit reaches; two fingers again, spread by fit over
    // that: the fit
    await glide(wide, wide * 0.6);
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(450);
    const pinched = (await sized(p)).scale;
    // the second pinch on the screen (no key under either finger at the smaller size)
    const lcd = await centre(p, "[data-lcd]");
    const on = (x, id) => ({ x, y: lcd.y, id });
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [on(lcd.x - 30, 0)] });
    await p.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [on(lcd.x - 30, 0), on(lcd.x + 30, 1)],
    });
    for (let i = 1; i <= 12; i++) {
      // (30 px, and what the two of them move before the size follows)
      const h = 30 + (36 * (times / pinched) - 30) * (i / 12);
      await p.send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [on(lcd.x - h, 0), on(lcd.x + h, 1)],
      });
      await sleep(30);
      steps.push((await sized(p)).scale);
    }
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(450);
    const spread = (await sized(p)).scale;
    const after = await state(p);
    const zoom = await p.eval("visualViewport.scale");
    // Ctrl with the wheel over the stage (a wheel event as a mouse or a trackpad pinch gives it, dispatched on the
    // stage's ground, since this window's touch has no wheel): one step, the browser's own zoom kept out
    const wheelTaken = await p.eval(`(() => {
      const e = new WheelEvent("wheel", { deltaY: 120, ctrlKey: true, bubbles: true, cancelable: true });
      document.querySelector("[data-phone-scroll]").dispatchEvent(e);
      return e.defaultPrevented;
    })()`);
    const wheeled = await sizedWhen(p, (z) => z.scale === less, "a step smaller by Ctrl and the wheel");
    // Ctrl+0: Fit
    const zero = { code: "Digit0", key: "0", windowsVirtualKeyCode: 48 };
    const ctrl = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17, location: 1 };
    await p.key(ctrl, true, { modifiers: 2 });
    await p.key(zero, true, { modifiers: 2 });
    await p.key(zero, false, { modifiers: 2 });
    await p.key(ctrl, false);
    const ctrl0 = await sizedWhen(p, (z) => z.size === "fit", "Ctrl+0: Fit");
    // kept per orientation: one step smaller here; turned, the wide stage's own size (none kept: the options'); back,
    // the tall one's
    await openSheet();
    await tap(p, await part("size-less"));
    const kept = await sizedWhen(p, (z) => z.size === String(less), "a step smaller, kept");
    await closeSheet();
    const turn = async (width, height, angle) => {
      await p.send("Emulation.setDeviceMetricsOverride", {
        ...portrait,
        width,
        height,
        screenOrientation: { type: angle === 0 ? "portraitPrimary" : "landscapePrimary", angle },
      });
    };
    await turn(portrait.height, portrait.width, 90);
    const turned = await sizedWhen(p, (z) => z.tall === false, "the stage turned");
    await turn(portrait.width, portrait.height, 0);
    const returned = await sizedWhen(p, (z) => z.tall === true, "the stage turned back");
    // larger than the stage, as chosen and turned there and back: its display in the stage's middle, as far as the phone
    // reaches
    const middleOf = () =>
      p.eval(`(() => {
        const c = document.querySelector("[data-phone-scroll]");
        const [s, d] = [c, document.querySelector("[data-lcd]")].map((e) => e.getBoundingClientRect());
        const way = (off, at, most) => ({ off: Math.round(off), at: Math.round(at), most, held: off < 0 ? at <= 1 : at >= most - 1 });
        return [
          way(d.x + d.width / 2 - s.x - c.clientWidth / 2, c.scrollLeft, c.scrollWidth - c.clientWidth),
          way(d.y + d.height / 2 - s.y - c.clientHeight / 2, c.scrollTop, c.scrollHeight - c.clientHeight),
        ];
      })()`);
    const larger3 = Math.min(8, less + 3 - between);
    await openSheet();
    for (let i = 0; i < 3; i++) {
      await tap(p, await part("size-more"));
      await sleep(400);
    }
    const chosen = await middleOf();
    await closeSheet();
    await turn(portrait.height, portrait.width, 90);
    await sizedWhen(p, (z) => z.tall === false, "the stage turned with a larger size");
    await turn(portrait.width, portrait.height, 0);
    const grown = await sizedWhen(p, (z) => z.tall === true && z.scale === larger3, "the larger size again");
    await sleep(400);
    const middle = await middleOf();
    return {
      ok:
        control !== null &&
        control.role === "group" &&
        control.name === "Screen size" &&
        JSON.stringify(control.parts.map((x) => x.item)) ===
          JSON.stringify(["size-less", "fit", "real", "size-more"]) &&
        control.parts.every((x) => x.h >= 44 && x.w >= 44) &&
        control.inside &&
        control.in_sheet &&
        larger.size === `${more}+` &&
        smaller.size === String(two) &&
        menu.items.some((i) => i.startsWith("Fit")) &&
        menu.real_disabled &&
        menu.least >= 44 &&
        menu.inside &&
        back.scale === drawn &&
        twoKeys.phone.scale === drawn &&
        !!twoKeysUp &&
        offKeys &&
        !!pressed &&
        !!letGo &&
        after.phone.keys_down.length === 0 &&
        pinched === pinchStepOf(times * pinchedBy(0.6, 2 * wide), drawn) &&
        spread === drawn &&
        // laid out only as the fingers lift: twelve moves at the fit, twelve at the size pinched to
        steps.every((x, i) => x === (i < 12 ? drawn : pinched)) &&
        zoom === 1 &&
        wheelTaken &&
        wheeled.scale === less &&
        ctrl0.scale === drawn &&
        kept.scale === less &&
        turned.size === "fit" &&
        returned.size === String(less) &&
        returned.scale === less &&
        [chosen, middle].every((m) => m.some((x) => x.most > 0) && m.every((x) => Math.abs(x.off) <= 2 || x.held)) &&
        errors.length === 0,
      fit: { drawn, times },
      control,
      larger,
      smaller,
      menu,
      two_keys: { down: twoKeys.phone.keys_down, scale: twoKeys.phone.scale },
      pinch: { off_keys: offKeys, steps, pinched, spread, zoom },
      wheeled,
      ctrl0,
      kept,
      turned,
      returned,
      grown,
      chosen,
      middle,
      errors,
    };
  } finally {
    await b.close();
  }
}
