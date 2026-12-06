// SPDX-License-Identifier: MPL-2.0
// The page's colour mode, set before its first frame: a classic script in the page's head, which holds the first frame
// until it has run (the page's module comes after that frame). It reads the mode this browser keeps, under
// `@ngfxe/ui-kit/theme`'s key, else the older one, as the module does once it runs (`readAppearance`,
// `applyAppearance`), so a person who chose the light mode never sees a dark first frame. The page's `color-scheme`
// (its ground and the browser's controls before the stylesheet loads) follows: dark unless the light or the system's
// mode was chosen. With storage closed to it, the page keeps its default, dark.
(function () {
  try {
    var modes = ["dark", "light", "system"];
    var schemes = { dark: "dark", light: "light", system: "light dark" };
    var store = window.localStorage;
    var mode = store.getItem("ngfxe.mode");
    if (modes.indexOf(mode) < 0) mode = store.getItem("ngfxe.theme");
    if (modes.indexOf(mode) < 0) return;
    document.documentElement.dataset.mode = mode;
    var scheme = document.querySelector('meta[name="color-scheme"]');
    if (scheme) scheme.setAttribute("content", schemes[mode]);
  } catch {
    // no storage: the page's default
  }
})();
