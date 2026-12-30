// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `opens` scene, on the demo core's communicator (`skins=communicator`): Close and Open
// (`../src/features/phone/shell/PoseSwitch.tsx`) in an upright phone's window, a sideways one, a tablet's and a
// desktop's, pressed by a finger or the mouse, on the desktop by the keyboard too. The machine's lid moves and the page
// follows it: the other display and the other keys, the phone whole on its stage with nothing to scroll, the same
// session of it, the move said. Open on a fine screen, it is as wide as the window has room for; on a phone's it is
// close up, and lies on its side where the window stands. The button and its neighbours stand still in every window, but
// for the button's words, longer until its first use: they end where they ended. The keyboard goes back to the phone
// after a pointer's press. In the sideways window the open phone has the whole screen by itself, and the closed one the
// bar beside it. Paused, a press moves nothing and says to resume the phone first. Its telephone is switched off and on
// in Actions, the phone running on: the bar says it is off, and the closed phone; open, where the phone leaves its
// power key unanswered, the row is greyed and says why.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep } from "../../../../../tools/browser/cdp.mjs";
import { barBack, keyCentre, menuAway, menuSection, QUARTERS, settledCentre, state, stateWhen } from "./drive.mjs";

const WINDOWS = {
  "390x844": { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
  "844x390": { width: 844, height: 390, deviceScaleFactor: 3, mobile: true },
  "820x1180": { width: 820, height: 1180, deviceScaleFactor: 2, mobile: true },
  "1440x900": { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
};
const SWITCH = "[data-pose-switch]";
/** What the page says at the stage's foot. */
const SAID = `document.querySelector("[data-note-strip]")?.textContent ?? ""`;
/** The window that stands, and the one on its side, whose whole screen the open phone has by itself. */
const UPRIGHT = "390x844";
const LYING = "844x390";
/** A key of the open phone. */
const SHIFT = "kb-lshift";
const ENTER = { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13, text: "\r" };
const ESCAPE = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
/** Each pose: the display it shows, what its button does, and the words of the move to it. */
const POSES = {
  open: { display: "main", button: "Close lid", leads: "closed", said: "The phone is open" },
  closed: { display: "cover", button: "Open lid", leads: "open", said: "The phone is closed" },
};
const RESUME = "Resume the phone first";
/** The power key's row in Actions, its words, and what it says where the key does nothing. */
const TELEPHONE = { row: "[data-power]", words: "Telephone on or off", wait: "Close lid first" };

/** The phone as the page shows it: its pose, session and displays, its keys, the button, where the bar's controls
 *  stand, which of them is the lid's, on a phone's window where each item of its status begins, whether the phone is
 *  whole in what scrolls it (the phone itself, as its scene has it: its box holds the buttons beside the case too,
 *  whose ground may run over the edge), how far anything round it scrolls, and what the keyboard is on. */
const seen = (p) =>
  p.eval(`(() => {
    const phone = document.querySelector("[data-phone-keys]");
    const shown = (s) => [...document.querySelectorAll(s)].filter((e) => !e.closest("[inert]"));
    const button = shown(${JSON.stringify(SWITCH)});
    const box = phone.getBoundingClientRect();
    const room = { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
    const scrolls = { x: 0, y: 0 };
    for (let e = phone.parentElement; e; e = e.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(e);
      if (![overflowX, overflowY].some((o) => o === "auto" || o === "scroll")) continue;
      const r = e.getBoundingClientRect();
      room.left = Math.max(room.left, r.left);
      room.top = Math.max(room.top, r.top);
      room.right = Math.min(room.right, r.right);
      room.bottom = Math.min(room.bottom, r.bottom);
      scrolls.x = Math.max(scrolls.x, e.scrollWidth - e.clientWidth);
      scrolls.y = Math.max(scrolls.y, e.scrollHeight - e.clientHeight);
    }
    scrolls.x = Math.max(scrolls.x, document.documentElement.scrollWidth - innerWidth);
    const { origin, scene } = window.__ngfxe.scene();
    const quarters = ${QUARTERS};
    const onPage = (x, y) =>
      quarters === 1 ? [box.right - y, box.top + x] : quarters === -1 ? [box.left + y, box.bottom - x] : [origin[0] + x, origin[1] + y];
    const corners = (scene.kept ? [scene.kept] : scene.items.map((i) => i.reach ?? i.body)).flatMap((b) => [
      onPage(b.x, b.y),
      onPage(b.x + b.w, b.y + b.h),
    ]);
    const [xs, ys] = [corners.map((c) => c[0]), corners.map((c) => c[1])];
    const own = { left: Math.min(...xs), top: Math.min(...ys), right: Math.max(...xs), bottom: Math.max(...ys) };
    const s = window.__ngfxe.state();
    return {
      pose: s.phone.pose,
      session: s.phone.session,
      paused: s.phone.paused,
      displays: [
        ...(phone.querySelector("[data-lcd]") ? ["main"] : []),
        ...[...phone.querySelectorAll("[data-sub-display]")].map((e) => e.dataset.subDisplay),
      ],
      keys: [...new Set([...phone.querySelectorAll("[data-key]")].map((e) => e.dataset.key))],
      buttons: button.map((e) => ({ leads: e.dataset.poseSwitch, name: e.getAttribute("aria-label") ?? e.innerText.trim() })),
      bar: shown("[data-pose-switch], [data-stage-view], [data-menu-toggle]").map((e) => {
        const r = e.getBoundingClientRect();
        return [r.left, r.top, r.width, r.height].map((v) => Math.round(v * 10) / 10);
      }),
      lid: shown("[data-pose-switch], [data-stage-view], [data-menu-toggle]").findIndex((e) => e.dataset.poseSwitch),
      status: shown("[data-status-line] [data-meters] > button").map(
        (e) => Math.round(e.getBoundingClientRect().left * 10) / 10,
      ),
      phone: [box.left, box.top, box.width, box.height].map((v) => Math.round(v * 10) / 10),
      across: Math.round((box.width / (room.right - room.left)) * 100) / 100,
      whole:
        own.left >= room.left - 1 && own.top >= room.top - 1 && own.right <= room.right + 1 && own.bottom <= room.bottom + 1,
      own: [own.left, own.top, own.right, own.bottom].map((v) => Math.round(v * 10) / 10),
      scrolls,
      on: document.activeElement === phone ? "phone" : button.includes(document.activeElement) ? "button" : null,
      said: s.diag.notices.map((n) => n.text),
    };
  })()`);

/** The least share of a stage the open phone is as wide as, where the screen is fine: it stands between two whole sizes,
 *  or a third to a half of an upright window would be left empty beside it, and in a sideways one it reaches into the
 *  corner between the phone's status and its controls. */
const ACROSS = { "390x844": 0.9, "844x390": 0.5, "820x1180": 0.9 };

/** What `now` shows is the pose `id`, whole: its display alone, its button, the phone on its stage. */
const stands = (now, id) =>
  now.pose === id &&
  now.displays.length === 1 &&
  now.displays[0] === POSES[id].display &&
  now.buttons.length === 1 &&
  POSES[id].button === now.buttons[0].name &&
  now.buttons[0].leads === POSES[id].leads &&
  now.keys.length > 0 &&
  now.whole &&
  now.scrolls.x <= 0 &&
  now.scrolls.y <= 0;

/** Whether the bar stands: the button and its neighbours where they were. The button is `first` narrower by a word as
 *  it is used, its end where it was, and nothing beside it moves. */
const barStands = (before, after, first) =>
  before.bar.length === after.bar.length &&
  before.bar.every(([x, y, w, h], i) => {
    const [x2, y2, w2, h2] = after.bar[i];
    if (!first) return x === x2 && y === y2 && w === w2 && h === h2;
    return y === y2 && h === h2 && Math.abs(x + w - (x2 + w2)) <= 0.5 && (i === before.lid || Math.abs(x - x2) <= 0.5);
  });

/** The page's facts for the scene's result: the keys counted. */
const brief = ({ keys, ...rest }) => ({ ...rest, keys: keys.length });

export async function opensScene({ page, url, tap, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const windows = [];
  const all = [];
  for (const [w, viewport] of Object.entries(WINDOWS)) {
    const at = new URL(url);
    at.search = "?core=demo&skins=communicator";
    const { b, p, errors } = await page({ viewport, at: at.href });
    const steps = [];
    const press = async (k) => {
      await p.key(k, true);
      await p.key(k, false);
    };
    /** A control pressed as this window's person does it: a finger, or the mouse. */
    const point = async (selector) => {
      const c = await settledCentre(p, selector);
      if (viewport.mobile) await tap(p, c);
      else await p.click(c.x, c.y);
    };
    const shot = async (name) => {
      if (!shots) return;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `opens-${w}-${steps.length + 1}-${name}.png`), Buffer.from(data, "base64"));
    };
    /** The button pressed by `how`: the phone in the pose `id`, said once, its keys other ones than before, the bar as
     *  it stood (`barStands`), the keyboard on `on`. */
    const move = async (name, id, how, on, first = false) => {
      await barBack(p);
      const before = await seen(p);
      await how();
      await stateWhen(p, (s) => s.phone.pose === id, 5000, `the phone ${id}`);
      await sleep(400);
      await shot(id);
      const whole = await p.eval(`document.querySelector('[data-immersive="on"]') !== null`);
      await barBack(p);
      await sleep(300);
      const after = await seen(p);
      const said = after.said.slice(before.said.length);
      steps.push({
        name,
        ok:
          stands(after, id) &&
          whole === (w === LYING && id === "open") &&
          after.session === before.session &&
          (id !== "open" || after.across >= (ACROSS[w] ?? 0)) &&
          !after.keys.some((k) => before.keys.includes(k)) &&
          barStands(before, after, first) &&
          (w !== UPRIGHT || before.status.join() === after.status.join()) &&
          said.length === 1 &&
          said[0] === POSES[id].said &&
          after.on === on,
        whole,
        before: brief(before),
        after: brief(after),
      });
    };
    const byHand = async () => {
      await barBack(p);
      await point(SWITCH);
    };
    /** Pause or Resume in the menu's Actions, the menu then put away. */
    const paused = async (yes) => {
      await menuSection(p, "actions");
      await point(`[data-pause="${yes ? "pause" : "resume"}"]`);
      await stateWhen(p, (s) => s.phone.paused === yes, 5000, yes ? "the phone paused" : "the phone resumed");
      await menuAway(p);
      await sleep(400);
    };
    /** The telephone switched in the menu's Actions until it is `to`, the phone on throughout, its bar saying it is off
     *  while it is; null: its row there does nothing and says why. */
    const telephone = async (name, to) => {
      await menuSection(p, "actions");
      const row = () =>
        p.eval(`(() => {
          const e = document.querySelector(${JSON.stringify(TELEPHONE.row)});
          const r = e.getBoundingClientRect();
          const cut = [...e.querySelectorAll("*")].some((c) => c.scrollWidth > c.clientWidth + 1 && c.clientWidth > 0);
          return { says: e.innerText.split("\\n").map((t) => t.trim()).filter(Boolean), off: e.disabled, cut, wide: r.width };
        })()`);
      const at = await row();
      await shot(`telephone-${to === null ? "waits" : to ? "to-on" : "to-off"}`);
      if (to !== null) {
        await point(TELEPHONE.row);
        await stateWhen(p, (s) => s.phone.telephone === to, 8000, name);
      }
      await menuAway(p);
      await sleep(400);
      const s = await state(p);
      const says = await p.eval(`document.querySelector("[data-net]")?.getAttribute("aria-label") ?? null`);
      await shot(`telephone-${to === true ? "on" : "off"}`);
      const want = to === null ? [TELEPHONE.words, TELEPHONE.wait] : [TELEPHONE.words];
      steps.push({
        name,
        ok:
          JSON.stringify(at.says) === JSON.stringify(want) &&
          at.off === (to === null) &&
          !at.cut &&
          s.phone.powered &&
          s.phone.telephone === (to === true) &&
          (says === "Network: Telephone off") === (to !== true),
        row: at,
        says,
        telephone: s.phone.telephone,
      });
    };
    try {
      await point('button[aria-label="Start Communicator"]');
      await stateWhen(p, (s) => s.phone.open && s.phone.state === "running", 20000, "the phone running");
      await sleep(400);
      const first = await seen(p);
      await shot("start");
      // it starts closed, and nothing is said of it: its picture shows it
      const quiet = !Object.values(POSES).some((o) => first.said.includes(o.said));
      steps.push({ name: "starts closed", ok: stands(first, "closed") && quiet, after: brief(first) });
      await move("Open first", "open", byHand, "phone", true);
      // the phone lies on its side in a window that stands: nothing is said of it, and a key moves nothing
      await sleep(900);
      const said = await p.eval(SAID);
      const lies = await seen(p);
      if (viewport.mobile) await tap(p, await keyCentre(p, SHIFT));
      await sleep(400);
      const used = await seen(p);
      steps.push({
        name: "the phone open, nothing said of how it is held",
        ok: said === "" && used.phone.join() === lies.phone.join(),
        said,
        phone: [lies.phone, used.phone],
      });
      await move("Close", "closed", byHand, "phone");
      await move("Open", "open", byHand, "phone");
      if (!viewport.mobile) {
        // the keyboard alone: it stays on the button, and Escape takes it to the phone
        const byKey = async () => {
          await p.eval(`document.querySelector(${JSON.stringify(SWITCH)}).focus()`);
          await press(ENTER);
        };
        await move("Close by the keyboard", "closed", byKey, "button");
        await move("Open by the keyboard", "open", byKey, "button");
        await press(ESCAPE);
        await sleep(200);
        const { on } = await seen(p);
        steps.push({ name: "Escape on the button", ok: on === "phone", on });
      }
      await paused(true);
      const before = await seen(p);
      await byHand();
      await sleep(600);
      const after = await seen(p);
      await shot("paused");
      steps.push({
        name: "Close, paused",
        ok:
          stands(after, "open") &&
          after.paused &&
          JSON.stringify(after.said.slice(before.said.length)) === JSON.stringify([RESUME]),
        before: brief(before),
        after: brief(after),
      });
      await paused(false);
      await move("Close, resumed", "closed", byHand, "phone");
      await telephone("the telephone off", false);
      await move("Open, its telephone off", "open", byHand, "phone");
      await telephone("the telephone, open", null);
      await move("Close, its telephone off", "closed", byHand, "phone");
      await telephone("the telephone on", true);
      const { phone } = await state(p);
      steps.push({ name: "still running", ok: phone.open && phone.state === "running", state: phone.state });
      all.push(...errors);
    } finally {
      await b.close();
    }
    windows.push({ window: w, ok: steps.every((s) => s.ok), steps });
  }
  return { ok: all.length === 0 && windows.every((w) => w.ok), windows, errors: all };
}
