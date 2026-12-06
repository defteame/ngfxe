// SPDX-License-Identifier: MPL-2.0
// The app's height: what `html`, `body`, `#root` and the running phone's view stand in (the CSS variable `--app-h`).
//
// Everywhere the dynamic viewport's height (`100dvh`), except in iOS's home-screen app, which uses the screen's own
// height. There a page laid out under the system's bars (`viewport-fit=cover`) whose height is a viewport-sized fixed
// container's, or `100%`, `100vh`, `-webkit-fill-available`, is left with a band at its foot as tall as the room
// `cover` adds: WebKit bug 237961 (https://bugs.webkit.org/show_bug.cgi?id=237961, "Standalone with viewport-fit cover
// … breaks position fixed and -webkit-fill-available"), and Safari 26.1's release notes: "Fixed a bottom gap appearing
// on layouts with viewport-sized fixed containers on iOS (158055568)". The screen's size is the one number iOS has
// right there: `screen.height` is its portrait height whatever the turn, so the shorter side is the height in
// landscape.

/** Whether the page runs as iOS's home-screen app (`navigator.standalone`: iOS's own, true there alone). */
export function iosHomeScreenApp(nav: Navigator): boolean {
  return (nav as Navigator & { standalone?: boolean }).standalone === true;
}

/** The app's height: the screen's, CSS pixels, in iOS's home-screen app (its long side upright, its short side turned);
 *  else the dynamic viewport's. */
export function appHeight(at: {
  iosApp: boolean;
  screen: Pick<Screen, "width" | "height">;
  landscape: boolean;
}): string {
  if (!at.iosApp || at.screen.width <= 0 || at.screen.height <= 0) return "100dvh";
  const long = Math.max(at.screen.width, at.screen.height);
  const short = Math.min(at.screen.width, at.screen.height);
  return `${at.landscape ? short : long}px`;
}

/** Keeps `--app-h` on the page's root, again at each resize and turn; returns its removal. */
export function keepAppHeight(win: Window = window): () => void {
  const root = win.document.documentElement;
  const set = () => {
    const turned = typeof win.matchMedia === "function" ? win.matchMedia("(orientation: landscape)").matches : null;
    root.style.setProperty(
      "--app-h",
      appHeight({
        iosApp: iosHomeScreenApp(win.navigator),
        screen: win.screen,
        landscape: turned ?? win.innerWidth > win.innerHeight,
      }),
    );
  };
  set();
  win.addEventListener("resize", set);
  win.addEventListener("orientationchange", set);
  return () => {
    win.removeEventListener("resize", set);
    win.removeEventListener("orientationchange", set);
  };
}
