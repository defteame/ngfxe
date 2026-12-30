// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `restore` scene, on the demo core: Restore in the running phone's Snapshots list asks before the phone
// starts again (`../src/features/home/RestoreAsk.tsx`), in a phone's window by a finger and in a desktop's by the mouse
// and by the keyboard alone. The question stands whole in the window with the keyboard on Cancel; Cancel, Escape and
// Enter leave the phone running as it was, the keyboard back on the row's Restore, or on the phone where the mouse
// asked in the list beside it; a yes starts it once from that snapshot.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { menuSection, settledCentre, state, stateWhen } from "./drive.mjs";

const WINDOWS = {
  390: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
  1440: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
};
const NAME = "Before the update";
const ROW = `[data-snapshot][aria-label=${JSON.stringify(NAME)}] button`;
const ANSWER = "[data-restore-ask] button";
const TAB = { code: "Tab", key: "Tab", windowsVirtualKeyCode: 9 };
const BACK = { ...TAB, modifiers: 8 };
const ENTER = { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13, text: "\r" };
const ESCAPE = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };

/** The question, null: none. Its title and words, the control the keyboard is on, whether it is whole in the window and
 *  each of its buttons whole in it, and whether anything of it scrolls sideways. */
const asked = (p) =>
  p.eval(`(() => {
    const el = document.querySelector("[data-restore-ask]");
    if (!el) return null;
    const inside = (r, o) => r.left >= o.left - 1 && r.top >= o.top - 1 && r.right <= o.right + 1 && r.bottom <= o.bottom + 1;
    const box = el.getBoundingClientRect();
    return {
      title: el.querySelector("h2")?.innerText ?? null,
      words: el.innerText.replace(/\\s+/g, " "),
      focus: el.contains(document.activeElement) ? document.activeElement.innerText.trim() : null,
      whole:
        inside(box, { left: 0, top: 0, right: innerWidth, bottom: innerHeight }) &&
        [...el.querySelectorAll("button")].every((b) => inside(b.getBoundingClientRect(), box)),
      sideways: el.scrollWidth - el.clientWidth,
    };
  })()`);

/** What has the keyboard: "row", the row's Restore; "phone"; null, anything else. */
const keyboardOn = (p) =>
  p.eval(`(() => {
    const at = document.activeElement;
    if (at?.closest(${JSON.stringify(ROW)}) && at.innerText.trim() === "Restore") return "row";
    return at?.closest("[data-phone-keys]") ? "phone" : null;
  })()`);

export async function restoreScene({ page, url, tap, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const windows = [];
  const all = [];
  for (const [w, viewport] of Object.entries(WINDOWS)) {
    const at = new URL(url);
    at.search = "?core=demo";
    const { b, p, errors } = await page({ viewport, at: at.href });
    const steps = [];
    const press = async (k) => {
      await p.key(k, true);
      await p.key(k, false);
    };
    /** A control pressed as this window's person does it: a finger, or the mouse. */
    const point = async (selector, text) => {
      const c = await settledCentre(p, selector, text);
      if (viewport.mobile) await tap(p, c);
      else await p.click(c.x, c.y);
    };
    const file = () =>
      p.eval(`document.querySelector(${JSON.stringify(ROW)})?.closest("[data-snapshot]").dataset.snapshot`);
    const running = async () => {
      const { phone, diag } = await state(p);
      // the snapshots the demo core has started a phone from, as its notices name them
      const from = diag.notices.map((n) => /^Started from the snapshot (.+)$/.exec(n.text)?.[1]).filter(Boolean);
      return { open: phone.open, state: phone.state, session: phone.session, from };
    };
    /** Restore of the row by `how`; the question as it then stands. */
    const ask = async (how) => {
      await how();
      await until(() => asked(p), 5000, "the question");
      await sleep(400);
      return asked(p);
    };
    /** The question given up by `how`: gone, the phone the one it was, the keyboard on `to` (`keyboardOn`'s). */
    const giveUp = async (name, open, how, to) => {
      const before = await running();
      const question = await ask(open);
      await how();
      await until(async () => (await asked(p)) === null, 5000, "the question gone");
      await sleep(400);
      const [after, on] = [await running(), await keyboardOn(p)];
      steps.push({
        name,
        ok:
          question.title === "Restore this snapshot?" &&
          question.words.includes(NAME) &&
          question.words.includes("what it has saved since is lost") &&
          !question.words.includes("earlier run") &&
          question.focus === "Cancel" &&
          question.whole &&
          question.sideways <= 0 &&
          before.state === "running" &&
          JSON.stringify(after) === JSON.stringify(before) &&
          on === to,
        question,
        before,
        after,
        on,
      });
    };
    /** A yes by `how`: another session of the phone, started from the snapshot, and only one. */
    const restore = async (name, open, how) => {
      const before = await running();
      const snapshot = await file();
      await ask(open);
      if (shots) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `restore-${w}-${steps.length + 1}.png`), Buffer.from(data, "base64"));
      }
      await how();
      await stateWhen(
        p,
        (s) => s.phone.open && s.phone.state === "running" && s.phone.session !== before.session,
        20000,
        "the phone from its snapshot",
      );
      const first = await running();
      await sleep(1500);
      const after = await running();
      steps.push({
        name,
        ok:
          (await asked(p)) === null &&
          JSON.stringify(after) === JSON.stringify(first) &&
          after.from.length === before.from.length + 1 &&
          snapshot.endsWith(`/${after.from.at(-1)}`),
        snapshot,
        before,
        after,
      });
    };
    const byHand = () => point(ROW, "Restore");
    try {
      await settledCentre(p, 'button[aria-label="Start Everyday phone"]', "");
      await point('button[aria-label="Start Everyday phone"]', "");
      await stateWhen(p, (s) => s.phone.open && s.phone.state === "running", 20000, "the phone running");
      await menuSection(p, "snapshots");
      // a phone's window has the list in a sheet over the phone, which keeps the keyboard
      await giveUp("Cancel", byHand, () => point(ANSWER, "Cancel"), viewport.mobile ? "row" : "phone");
      if (!viewport.mobile) {
        // the keyboard alone: from the phone back to the row's Restore, where the question then leaves it
        for (let i = 0; i < 60 && (await keyboardOn(p)) !== "row"; i++) await press(BACK);
        if ((await keyboardOn(p)) !== "row") throw new Error("Shift+Tab did not reach the row's Restore");
        const byKey = () => press(ENTER);
        await giveUp("Escape", byKey, () => press(ESCAPE), "row");
        await giveUp("Enter, on Cancel", byKey, () => press(ENTER), "row");
        await restore("a yes by the keyboard", byKey, async () => {
          await press(TAB);
          const on = (await asked(p))?.focus;
          if (on !== "Restore") throw new Error(`Tab went to ${String(on)}, not to Restore`);
          await press(ENTER);
        });
        await menuSection(p, "snapshots");
      }
      await restore("a yes", byHand, () => point(ANSWER, "Restore"));
      all.push(...errors);
    } finally {
      await b.close();
    }
    windows.push({ width: Number(w), ok: steps.every((s) => s.ok), steps });
  }
  return { ok: all.length === 0 && windows.every((w) => w.ok), windows, errors: all };
}
