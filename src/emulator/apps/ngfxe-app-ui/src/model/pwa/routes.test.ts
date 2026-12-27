// SPDX-License-Identifier: MPL-2.0
// What the installable page's service worker does with each request: the page from the network first and the gate's
// answers passed on, the build's files from its cache, and everything it must never keep left to the network.

import { describe, expect, it } from "vitest";

import type { Build } from "./build";
import { loaderTag, withLoader } from "@ngfxe/ui-tokens/vite";

import { collectorTag, withCollector } from "../../../build/diag.ts";

import {
  cacheName,
  foreignFiles,
  keepable,
  keptAs,
  namedFiles,
  networkAnswers,
  routeOf,
  staleCache,
  type Asked,
} from "./routes";

const BUILD: Build = {
  version: "0123456789abcdef",
  shell: [
    "./",
    "assets/main-AAAA.js",
    "assets/ngfxe_web_core_lle_bg-EEEE.wasm",
    "pass/code-CCCCCCCC.js",
    "icon-192.png",
  ],
  later: ["assets/ngfxe_web_factory_bg-FFFF.wasm"],
};

const asked = (path: string, more: Partial<Asked> = {}): Asked => ({
  path,
  search: "",
  navigate: false,
  method: "GET",
  range: false,
  authorized: false,
  sameOrigin: true,
  ...more,
});

describe("the worker's routes", () => {
  it("takes a visit to the page from the network first, and the installed app's start on a gated site", () => {
    expect(routeOf(asked("", { navigate: true }), BUILD)).toBe("page");
    expect(routeOf(asked("index.html", { navigate: true }), BUILD)).toBe("page");
    expect(routeOf(asked("", { navigate: true, search: "?try=rh-20" }), BUILD)).toBe("page");
    expect(routeOf(asked("pass/", { navigate: true, search: "?start" }), BUILD)).toBe("start");
    // the access link's page itself, Try it's pages, another folder: the network's
    for (const path of ["pass/", "try/rh-20/", "studio/", "c/abc"])
      expect(routeOf(asked(path, { navigate: true }), BUILD)).toBe("network");
  });

  it("serves the build's files, the skins' pictures and a development build's themes from the cache", () => {
    for (const path of ["assets/main-AAAA.js", "assets/ngfxe_web_core_lle_bg-EEEE.wasm", "pass/code-CCCCCCCC.js"])
      expect(routeOf(asked(path), BUILD)).toBe("file");
    expect(routeOf(asked("assets/ngfxe_web_factory_bg-FFFF.wasm"), BUILD)).toBe("file");
    expect(routeOf(asked("skins/rh-20/grey-front.webp"), BUILD)).toBe("file");
    for (const path of [
      "themes/loader.0123456789.js",
      "themes/spare/theme.0123456789.css",
      "themes/spare/fonts/a.woff2",
    ])
      expect(routeOf(asked(path), BUILD), path).toBe("file");
  });

  it("keeps a skin's file under its sum too, so a later build's page is not answered with this one's", () => {
    const picture = "skins/rh-20/grey-front.webp";
    expect(routeOf(asked(picture, { search: "?0123456789" }), BUILD)).toBe("file");
    expect(keptAs(picture, "?0123456789", BUILD)).toBe(`${picture}?0123456789`);
    expect(keptAs(picture, "?9876543210", BUILD)).not.toBe(keptAs(picture, "?0123456789", BUILD));
    expect(keptAs(picture, "", BUILD)).toBe(picture);
    // the build's own files, named by their sums: by the path alone, as the install keeps them
    for (const path of ["assets/main-AAAA.js", "assets/ngfxe_web_factory_bg-FFFF.wasm"])
      expect(keptAs(path, "?x", BUILD)).toBe(path);
  });

  it("never touches the environment, the images, the sounds, the gate's page, another origin, a range, credentials", () => {
    for (const path of [
      "env.json",
      "images/manifest.json",
      "images/files/aa.nor.gz",
      "sounds/calls/echo-cue.opus",
      "pass/gate.json",
      "pass/pass.js",
      "sw.js",
      "assets/main-OLD.js",
      "",
    ])
      expect(routeOf(asked(path), BUILD), path).toBe("network");
    expect(routeOf(asked("assets/main-AAAA.js", { sameOrigin: false }), BUILD)).toBe("network");
    expect(routeOf(asked("assets/main-AAAA.js", { method: "POST" }), BUILD)).toBe("network");
    expect(routeOf(asked("skins/rh-20/grey-front.webp", { range: true }), BUILD)).toBe("network");
    expect(routeOf(asked("assets/main-AAAA.js", { authorized: true }), BUILD)).toBe("network");
  });

  it("keeps an answer only whole, of its own origin, not redirected; passes the gate's answers on", () => {
    expect(keepable({ status: 200, type: "basic", redirected: false })).toBe(true);
    for (const r of [
      { status: 206, type: "basic", redirected: false },
      { status: 403, type: "basic", redirected: false },
      { status: 429, type: "basic", redirected: false },
      { status: 200, type: "cors", redirected: false },
      { status: 200, type: "basic", redirected: true },
      { status: 0, type: "opaqueredirect", redirected: false },
    ])
      expect(keepable(r), JSON.stringify(r)).toBe(false);
    // a visit: the page, the gate's refusal and rate limit and redirect are the site's word; a failing server is not
    for (const status of [200, 403, 429, 404])
      expect(networkAnswers({ status, type: "basic", redirected: false })).toBe(true);
    expect(networkAnswers({ status: 0, type: "opaqueredirect", redirected: false })).toBe(true);
    for (const status of [500, 502, 503])
      expect(networkAnswers({ status, type: "basic", redirected: false })).toBe(false);
  });

  it("names its caches by the build, drops another build's alone, and reads the files a page names", () => {
    expect(cacheName(BUILD.version)).toBe("ngfxe-app-0123456789abcdef");
    expect(staleCache("ngfxe-app-fedcba9876543210", BUILD.version)).toBe(true);
    expect(staleCache(cacheName(BUILD.version), BUILD.version)).toBe(false);
    expect(staleCache("another-page-cache", BUILD.version)).toBe(false);
    const html =
      '<link rel="icon" href="./favicon.svg"><script type="module" crossorigin src="./assets/main-AAAA.js"></script>' +
      '<link rel="modulepreload" href="./pass/code-CCCCCCCC.js"><a href="https://ngfxe.com/">';
    expect(namedFiles(html)).toEqual(["favicon.svg", "assets/main-AAAA.js", "pass/code-CCCCCCCC.js"]);
  });

  it("refuses a page naming files its build does not hold, but for what it keeps on use: a development build's themes", () => {
    // the install's check (`../../sw/sw.ts` throws where it names any): the page against the build's list
    const before = (html: string) => namedFiles(html).filter((f) => !BUILD.shell.includes(f));
    // a release's page: what it names, all the build's; and one of another deploy: refused, as the check had it before
    const release =
      '<link rel="icon" href="./icon-192.png"><script type="module" crossorigin src="./assets/main-AAAA.js"></script>' +
      '<link rel="modulepreload" href="./pass/code-CCCCCCCC.js">';
    const stale = release.replace("main-AAAA", "main-BBBB");
    for (const page of [release, stale]) expect(foreignFiles(page, BUILD)).toEqual(before(page));
    expect(foreignFiles(release, BUILD)).toEqual([]);
    expect(foreignFiles(stale, BUILD)).toEqual(["assets/main-BBBB.js"]);
    // the development build's page, its themes' loader laid in it as its build does (`@ngfxe/ui-tokens`'s own tag):
    // the loader is kept on use, never another build's
    const loader = "loader.0123456789.js";
    const dev = withLoader(release, loader);
    expect(dev).toContain(loaderTag(loader));
    expect(before(dev)).toEqual(["themes/loader.0123456789.js"]);
    expect(foreignFiles(dev, BUILD)).toEqual([]);
    // and refused still where it names a bundle not its build's, or a folder that only begins like the themes'
    expect(foreignFiles(withLoader(stale, loader), BUILD)).toEqual(["assets/main-BBBB.js"]);
    const near = release.replace("</script>", '</script><script type="module" src="./assets/themes/x.js"></script>');
    expect(foreignFiles(near, BUILD)).toEqual(["assets/themes/x.js"]);
    // and where it names a file kept on use whose name carries no hash of its bytes (a skin's picture, a theme's font):
    // kept under that name, it could be another build's bytes
    const picture = release.replace(
      "</script>",
      '</script><link rel="preload" as="image" href="./skins/rh-12/green-front.webp">',
    );
    expect(foreignFiles(picture, BUILD)).toEqual(["skins/rh-12/green-front.webp"]);
    const font = withLoader(release, loader).replace(
      "</script>",
      '</script><link rel="preload" as="font" href="./themes/spare/fonts/a.woff2">',
    );
    expect(foreignFiles(font, BUILD)).toEqual(["themes/spare/fonts/a.woff2"]);
  });

  it("keeps a development build's diagnostics' collector on use, and takes it for none of another build's", () => {
    // the page as the development build has it: its themes' loader and its collector's tag (`../../../build/diag.ts`)
    const release =
      '<link rel="icon" href="./icon-192.png"><script type="module" crossorigin src="./assets/main-AAAA.js"></script>';
    const collector = "./diag/collector.0123456789.js";
    const dev = withCollector(withLoader(release, "loader.0123456789.js"), collector);
    expect(dev).toContain(collectorTag(collector));
    expect(foreignFiles(dev, BUILD)).toEqual([]);
    expect(routeOf(asked("diag/collector.0123456789.js"), BUILD)).toBe("file");
    // a collector named without its bytes' hash is refused, as any kept file named so
    expect(foreignFiles(withCollector(release, "./diag/collector.js"), BUILD)).toEqual(["diag/collector.js"]);
  });
});
