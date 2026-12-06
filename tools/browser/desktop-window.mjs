// SPDX-License-Identifier: MPL-2.0
// Checks of the desktop window, shared by the emulator's desktop tests (src/emulator/apps/ngfxe-app-ui/test/
// desktop-e2e.mjs) and the firmware studio's (studio-desktop-e2e.mjs). Through the page and the test host behind the
// program (`test_host`, whose `window` answer gives the title, theme, the page's choice and whether it is dark, the
// kept choice, the size and the minimum size), they check: the window's title is the page's with the program's name
// after it; the title bar and background follow the page's theme, and the choice is kept for the next start; the first
// and minimum sizes; and the page keeps the web view's own keys and menu from it (`@ngfxe/host-web/desktop`).

import { until } from "./cdp.mjs";

/** An expression for the page: dispatches keys' `keydown` and a right button's `contextmenu`, and returns whether the
 *  page cancelled each (then the web view does nothing with it). */
const KEYS_AND_MENU = `(() => {
  const press = (init) => {
    const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    document.body.dispatchEvent(e);
    return e.defaultPrevented;
  };
  const menu = (el) => {
    const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 });
    el.dispatchEvent(e);
    return e.defaultPrevented;
  };
  const field = document.createElement("input");
  document.body.append(field);
  const out = {
    taken: {
      F5: press({ key: "F5", code: "F5" }),
      "Ctrl+R": press({ key: "r", code: "KeyR", ctrlKey: true }),
      "Ctrl+Shift+R": press({ key: "R", code: "KeyR", ctrlKey: true, shiftKey: true }),
      "Ctrl+F": press({ key: "f", code: "KeyF", ctrlKey: true }),
      "Ctrl+P": press({ key: "p", code: "KeyP", ctrlKey: true }),
      "Ctrl+U": press({ key: "u", code: "KeyU", ctrlKey: true }),
      "Alt+Left": press({ key: "ArrowLeft", code: "ArrowLeft", altKey: true }),
      F3: press({ key: "F3", code: "F3" }),
    },
    left: {
      a: press({ key: "a", code: "KeyA" }),
      "Ctrl+C": press({ key: "c", code: "KeyC", ctrlKey: true }),
      "Ctrl+V": press({ key: "v", code: "KeyV", ctrlKey: true }),
      "Ctrl+Alt+S": press({ key: "ś", code: "KeyS", ctrlKey: true, altKey: true }),
    },
    menu: { page: menu(document.body), field: menu(field) },
  };
  field.remove();
  return out;
})()`;

/**
 * Runs the checks above on page `p` of `program`, whose window opens at `size` (logical pixels) with minimum size
 * `least`. Returns what was seen, with `ok` when every check held. The page's title and theme are restored.
 */
export async function windowChecks(p, { program, size, least, ms = 30000 }) {
  let last = null;
  const when = (f, what) =>
    until(
      async () => {
        last = (await p.host({})).window;
        return last && f(last) ? last : null;
      },
      ms,
      what,
    ).catch((e) => {
      throw new Error(`${e.message}; the window: ${JSON.stringify(last)}`);
    });
  // the shells' rule (`look::title`): the page's title, then the program's name, unless it names the program already
  const named = (t) => {
    const s = t.trim();
    if (s === "") return program;
    if (s === program || s.startsWith(`${program} `) || s.endsWith(` ${program}`)) return s;
    return `${s} — ${program}`;
  };
  const near = (a, b) => Math.abs(a[0] - b[0]) <= 1 && Math.abs(a[1] - b[1]) <= 1;
  const r = {};

  const page = await p.eval("document.title");
  r.title = (await when((w) => w.title === named(page), "the window's title")).title;
  await p.eval(`document.title = "Title probe"; true`);
  r.followed = (await when((w) => w.title === named("Title probe"), "the window's title following the page's")).title;
  await p.eval(`document.title = ${JSON.stringify(page)}; true`);
  await when((w) => w.title === named(page), "the window's title as it was");

  // the theme: title bar and background follow the page, the choice is kept
  const was = await p.eval("document.documentElement.dataset.mode ?? null");
  r.themes = {};
  for (const t of ["light", "dark", "system"]) {
    await p.eval(`document.documentElement.dataset.mode = ${JSON.stringify(t)}; true`);
    const w = await when(
      (x) => x.choice === t && x.kept === t && (t === "system" || (x.theme === t && x.dark === (t === "dark"))),
      `the window in the ${t} theme`,
    );
    r.themes[t] = { theme: w.theme, dark: w.dark };
  }
  if (was !== null) {
    await p.eval(`document.documentElement.dataset.mode = ${JSON.stringify(was)}; true`);
    await when((x) => x.choice === was && x.kept === was, "the page's theme as it was");
  }

  // its size and minimum size: Windows holds a drag at the minimum but not a program's own resize, so the host reports
  // it rather than this trying it. A screen too small for the opening size (a console's 1024 × 768) fits the window to
  // the room there is.
  const w = await when(() => true, "the window");
  r.size = w.size;
  r.least = w.least;
  r.screen = await p.eval("[screen.availWidth, screen.availHeight]");
  const room = r.screen[0] < size[0] + 64 || r.screen[1] < size[1] + 64;
  const sized = near(r.size, size) || (room && r.size[0] >= least[0] && r.size[1] >= least[1]);

  // the web view's own keys and menu are kept from it, except where they are wanted
  const k = await p.eval(KEYS_AND_MENU);
  r.keys = k;
  r.ok =
    sized &&
    near(r.least, least) &&
    Object.values(k.taken).every(Boolean) &&
    !Object.values(k.left).some(Boolean) &&
    k.menu.page &&
    !k.menu.field;
  return r;
}
