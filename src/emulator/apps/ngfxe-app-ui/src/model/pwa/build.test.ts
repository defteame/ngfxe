// SPDX-License-Identifier: MPL-2.0
// The installable page's offline copy: which files the worker keeps and when, the version a change of any of them
// moves, and the description as the worker reads it back.

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import {
  BUILD_PLACEHOLDER,
  describeBuild,
  KEPT_UNSUMMED,
  kindOf,
  PAGE,
  readBuild,
  scriptName,
  unsummed,
  type BuildFile,
} from "./build";
import { THEME_COLOURS } from "./offer";
import { KEPT_ON_USE } from "./routes";

const sha = (parts: (string | Uint8Array)[]) => {
  const h = createHash("sha256");
  for (const p of parts) h.update(p);
  return h.digest("hex");
};

/** A build as Vite's bundle and the page's static files give it. */
const FILES: BuildFile[] = [
  { name: "index.html", bytes: '<script src="./assets/main-AAAA.js"></script>' },
  { name: "assets/main-AAAA.js", bytes: "main" },
  { name: "assets/main-BBBB.css", bytes: "css" },
  { name: "assets/geist-latin-wght-normal-CCCC.woff2", bytes: new Uint8Array([1, 2]) },
  { name: "assets/ngfxe_web_core_bg-DDDD.wasm", bytes: new Uint8Array([0, 97, 115, 109]) },
  { name: "assets/ngfxe_web_core_lle_bg-EEEE.wasm", bytes: new Uint8Array([0, 97, 115, 109, 1]) },
  { name: "assets/ngfxe_web_factory_bg-FFFF.wasm", bytes: new Uint8Array([3]) },
  { name: "assets/ngfxe_web_factory_lle_bg-GGGG.wasm", bytes: new Uint8Array([4]) },
  { name: "pass/index.html", bytes: "pass" },
  { name: "pass/pass.js", bytes: "pass" },
  { name: "pass/code-CCCCCCCC.js", bytes: "code" },
  { name: "try/rh-20/index.html", bytes: "try" },
  { name: ".vite/manifest.json", bytes: "{}" },
  { name: "sw.js", bytes: BUILD_PLACEHOLDER },
  { name: "manifest.webmanifest", bytes: "{}" },
  { name: "icon-192.png", bytes: new Uint8Array([5]) },
];

describe("the installable page's offline copy", () => {
  it("keeps the page, its scripts, the core's modules and the app's code at install, the factory's on use", () => {
    const b = describeBuild(FILES, sha);
    expect(b.shell).toEqual([
      PAGE,
      "assets/geist-latin-wght-normal-CCCC.woff2",
      "assets/main-AAAA.js",
      "assets/main-BBBB.css",
      "assets/ngfxe_web_core_bg-DDDD.wasm",
      "assets/ngfxe_web_core_lle_bg-EEEE.wasm",
      "icon-192.png",
      "manifest.webmanifest",
      "pass/code-CCCCCCCC.js",
    ]);
    expect(b.later).toEqual(["assets/ngfxe_web_factory_bg-FFFF.wasm", "assets/ngfxe_web_factory_lle_bg-GGGG.wasm"]);
    // never: the worker, the build's records, the access link's page, Try it's pages, the licence and the notices
    for (const never of [
      "sw.js",
      ".vite/manifest.json",
      "pass/index.html",
      "pass/pass.js",
      "try/rh-20/index.html",
      "LICENSE.txt",
      "NOTICE.txt",
      "THIRD-PARTY-NOTICES.txt",
    ])
      expect(kindOf(never)).toBeNull();
  });

  it("keeps a family's modules and their workers' scripts on use, never at install", () => {
    const family: BuildFile[] = [
      { name: "assets/ngfxe_web_machine_fam_bg-HHHH.wasm", bytes: new Uint8Array([6]) },
      { name: "assets/ngfxe_web_factory_fam_bg-IIII.wasm", bytes: new Uint8Array([7]) },
      { name: "assets/worker-fam-JJJJ.js", bytes: "worker" },
      { name: "assets/worker-maker-fam-KKKK.js", bytes: "maker" },
      { name: "assets/famous-LLLL.js", bytes: "not the family's" },
    ];
    const b = describeBuild([...FILES, ...family], sha, ["fam"]);
    expect(b.later).toEqual([
      "assets/ngfxe_web_factory_bg-FFFF.wasm",
      "assets/ngfxe_web_factory_fam_bg-IIII.wasm",
      "assets/ngfxe_web_factory_lle_bg-GGGG.wasm",
      "assets/ngfxe_web_machine_fam_bg-HHHH.wasm",
      "assets/worker-fam-JJJJ.js",
      "assets/worker-maker-fam-KKKK.js",
    ]);
    expect(b.shell).toContain("assets/famous-LLLL.js");
    // without the family named, every one of its scripts is the shell's, as any other
    expect(kindOf("assets/worker-fam-JJJJ.js")).toBe("shell");
    // a family whose name is two words, as the modules' and the scripts' names spell it
    for (const name of ["assets/ngfxe_web_machine_fam_two_bg-HHHH.wasm", "assets/worker-maker-fam-two-KKKK.js"]) {
      expect(kindOf(name, ["fam-two"])).toBe("later");
      expect(kindOf(name, ["am-two"])).toBe("shell");
    }
  });

  it("moves its version with any kept file's bytes or name, and only then", () => {
    const v = describeBuild(FILES, sha).version;
    expect(v).toMatch(/^[0-9a-f]{16}$/);
    expect(describeBuild([...FILES].reverse(), sha).version).toBe(v);
    const changed = (i: number, bytes: string) => FILES.map((f, k) => (k === i ? { ...f, bytes } : f));
    expect(describeBuild(changed(1, "main, changed"), sha).version).not.toBe(v);
    expect(describeBuild(changed(0, "a new page"), sha).version).not.toBe(v);
    // a file never kept moves nothing
    expect(describeBuild(changed(8, "another pass page"), sha).version).toBe(v);
    const renamed = FILES.map((f, k) => (k === 2 ? { ...f, name: "assets/main-ZZZZ.css" } : f));
    expect(describeBuild(renamed, sha).version).not.toBe(v);
  });

  it("names every script by a sum of its bytes, but for the worker's and the access link's own", () => {
    expect([scriptName("sw", true), scriptName("pass", true)]).toEqual(["sw.js", "pass/pass.js"]);
    for (const name of ["sw.js", "pass/pass.js"]) expect(kindOf(name), name).toBeNull();
    for (const [chunk, entry] of [
      ["main", true],
      ["pass-code", false],
      ["PhoneView", false],
    ] as const)
      expect(scriptName(chunk, entry), chunk).toMatch(/-\[hash\]\.js$/);
    // what the access link's page shares with the app stays in its folder, and is kept for the app
    const shared = scriptName("pass-code", false).replace("[hash]", "BHP0Apfb");
    expect(shared).toBe("pass/code-BHP0Apfb.js");
    expect(kindOf(shared)).toBe("shell");
  });

  it("finds a kept file without a sum in its name, which the worker of the build before would answer for", () => {
    const summed = FILES.map((f) => ({ ...f, name: f.name.replace(/-(([A-Z])\2{3})\./, "-$1$1.") }));
    expect(unsummed(summed)).toEqual([]);
    const fixed = (name: string, more: Partial<BuildFile> = {}) => unsummed([...summed, { name, bytes: "", ...more }]);
    expect(fixed("pass/code.js")).toEqual(["pass/code.js"]);
    expect(fixed("assets/ngfxe_web_factory_bg.wasm")).toEqual(["assets/ngfxe_web_factory_bg.wasm"]);
    expect(fixed("assets/worker-fam.js")).toEqual(["assets/worker-fam.js"]);
    // a word of eight letters reads as a sum: of a script, the bundler's word is taken
    expect(fixed("assets/the-language.js", { summed: false })).toEqual(["assets/the-language.js"]);
    // what no worker keeps may have any name
    expect(fixed("pass/pass.js", { summed: false })).toEqual([]);
  });

  it("keeps a file under a fixed name only for a reason written down, and no script that imports", () => {
    const pub = join(import.meta.dirname, "..", "..", "..", "public");
    for (const name of [...readdirSync(pub), ...KEPT_ON_USE]) expect(KEPT_UNSUMMED[name], name).toMatch(/\w/);
    const scripts = Object.keys(KEPT_UNSUMMED).filter((n) => n.endsWith(".js"));
    expect(scripts).toEqual(["appearance.js"]);
    for (const name of scripts)
      expect(readFileSync(join(pub, name), "utf8"), name).not.toMatch(/^\s*(?:import|export)\b|\bimport\s*\(/m);
  });

  it("is read back by the worker as written, and refused when it is not a build's", () => {
    const b = describeBuild(FILES, sha);
    expect(readBuild(JSON.stringify(b))).toEqual(b);
    expect(() => readBuild(BUILD_PLACEHOLDER)).toThrow();
    expect(() => readBuild(JSON.stringify({ ...b, version: "x" }))).toThrow(/version/);
    expect(() => readBuild(JSON.stringify({ ...b, shell: [1] }))).toThrow(/lists/);
  });

  it("is the page's manifest: the app at its folder, full screen first, the palette's colours, its icons", () => {
    const app = join(import.meta.dirname, "..", "..", "..");
    const m = JSON.parse(readFileSync(join(app, "public", "manifest.webmanifest"), "utf8")) as Record<string, unknown>;
    expect([m.id, m.start_url, m.scope]).toEqual(["./", "./", "./"]);
    expect([m.display, m.display_override, m.orientation]).toEqual(["standalone", ["fullscreen", "standalone"], "any"]);
    expect([m.theme_color, m.background_color]).toEqual([THEME_COLOURS.dark, THEME_COLOURS.dark]);
    const icons = m.icons as { src: string; sizes: string; purpose: string }[];
    expect(icons.map((i) => `${i.src} ${i.sizes} ${i.purpose}`)).toEqual([
      "icon-192.png 192x192 any",
      "icon-512.png 512x512 any",
      "icon-maskable-512.png 512x512 maskable",
    ]);
    // the page links it with the site's cookies (a gated site's edge asks every path for its code)
    const page = readFileSync(join(app, "index.html"), "utf8");
    expect(page).toContain('<link rel="manifest" href="/manifest.webmanifest" crossorigin="use-credentials" />');
    expect(page).toContain(`<meta name="theme-color" content="${THEME_COLOURS.dark}" />`);
  });
});
