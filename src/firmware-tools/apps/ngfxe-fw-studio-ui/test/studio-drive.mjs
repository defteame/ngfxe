// SPDX-License-Identifier: MPL-2.0
// Helpers that drive the firmware studio's page as a person does, shared by studio-e2e.mjs (browser) and
// studio-desktop-e2e.mjs (desktop), over a page `p` with `eval` and a mouse `click(x, y)`. What the page shows is read
// from the DOM and its test hook `window.__ngfxeStudio.state()`.

import { until } from "../../../../../tools/browser/cdp.mjs";

/** The studio's helpers over the page `p`, each wait at most `timeoutMs`. */
export function studioDriver(p, timeoutMs) {
  const state = () => p.eval("window.__ngfxeStudio ? window.__ngfxeStudio.state() : null");
  let last = null;
  /** The page's state once `pred` holds of it. */
  const when = (pred, what, ms = timeoutMs) =>
    until(
      async () => {
        const s = await state();
        last = s;
        return s && pred(s) ? s : null;
      },
      ms,
      what,
    ).catch((e) => {
      throw new Error(`${e.message}; the page's state: ${JSON.stringify(last).slice(0, 600)}`);
    });
  /** A row of the tree clicked by its label (the row brought into view first). */
  const row = async (label) => {
    await when((s) => s.rows.includes(label), `the row ${label}`);
    const ok = await p.eval(`(() => {
      const el = [...document.querySelectorAll('[role="treeitem"]')].find((e) => e.getAttribute("aria-label") === ${JSON.stringify(label)});
      if (!el) return false;
      el.scrollIntoView({ block: "center" });
      el.click();
      return true;
    })()`);
    if (!ok) throw new Error(`no row ${label}`);
  };
  /** Where the first element matching `selector` named `name` is (its text or its label: `exact`, else its start),
   *  once one is enabled, no dialog but its own covers it, and it has settled — brought into view, still across two
   *  frames (a dialog zooms in as it opens) and the element the pointer would hit there. */
  const place = (selector, name, exact, what) =>
    until(
      () =>
        p.eval(`(async () => {
          const named = (e) => {
            const n = e.getAttribute("aria-label") ?? e.textContent.trim();
            return ${exact ? `n === ${JSON.stringify(name)}` : `n.startsWith(${JSON.stringify(name)})`};
          };
          const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => named(e) && !e.disabled && e.getAttribute("aria-disabled") !== "true" && !e.hasAttribute("data-disabled"));
          if (!el) return null;
          // a dialog closing still takes the pointer: wait for it unless the element is the dialog's
          const dialog = document.querySelector('[role="alertdialog"], [role="dialog"]');
          if (dialog && !dialog.contains(el)) return null;
          el.scrollIntoView({ block: "center" });
          const a = el.getBoundingClientRect();
          await new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)));
          const b = el.getBoundingClientRect();
          const moved = Math.abs(a.left - b.left) + Math.abs(a.top - b.top) + Math.abs(a.width - b.width) + Math.abs(a.height - b.height);
          if (moved > 0.5) return null;
          const x = b.left + b.width / 2;
          const y = b.top + b.height / 2;
          const hit = document.elementFromPoint(x, y);
          return hit && (hit === el || el.contains(hit)) ? { x, y } : null;
        })()`),
      timeoutMs,
      what,
    );
  /** A button (or a tab) clicked with the mouse by its name, the first that is. */
  const button = async (name) => {
    const at = await place('button, [role="tab"]', name, true, `the button ${name}`);
    await p.click(at.x, at.y);
  };
  /** A menu of the menu bar opened with the mouse, then its items clicked in turn (a submenu's item after the item
   *  that opens it): each by the start of its text (its shortcut follows it). */
  const menu = async (bar, ...items) => {
    const at = await place('[role="menuitem"], [role="menubar"] button', bar, true, `the menu ${bar}`);
    await p.click(at.x, at.y);
    for (const item of items) {
      const it = await place('[role="menuitem"]', item, false, `the menu item ${item}`);
      await p.click(it.x, it.y);
    }
  };
  const text = () => p.eval("document.body.innerText");
  return { state, when, row, button, menu, text, place };
}
