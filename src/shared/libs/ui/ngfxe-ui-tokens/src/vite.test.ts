// SPDX-License-Identifier: MPL-2.0
// The themes in a page's build: the shape asked for; the themes' folder (every theme but the default, scoped, with its
// fonts and their licences, and the loader); the loader on a page of its own, which fetches nothing until another theme
// is wanted, then that theme's stylesheet once; and the one tag `index.html` gains.

import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { afterAll, describe, expect, it } from "vitest";

import { loadTheme, themeFolders } from "./gen.ts";
import type { ThemeDefinition } from "./theme.ts";
import { loaderTag, packageOf, themeFiles, themesShape, withLoader, withoutLoader, type ThemeSource } from "./vite.ts";

const HERE = dirname(fileURLToPath(import.meta.url));

/** The default theme, and a theme of the test's own beside it: the default's values under another id. */
async function sources(): Promise<ThemeSource[]> {
  const folder = themeFolders().find((f) => f.endsWith("ngfxe-theme-default"));
  if (folder === undefined) throw new Error("no default theme beside the tokens");
  const base: ThemeDefinition = await loadTheme(folder);
  return [
    { folder, theme: base },
    { folder: HERE, theme: { ...base, id: "probe", name: "Probe", stage: { default: "dynamic", lights: [] } } },
  ];
}

describe("the build's shape", () => {
  it("is the variable's, else the default alone -- on the development server as in a build: every theme is asked for", () => {
    expect(themesShape("build", {})).toBe("default");
    expect(themesShape("serve", {})).toBe("default");
    expect(themesShape("serve", { NGFXE_UI_THEMES: "all" })).toBe("all");
    expect(themesShape("build", { NGFXE_UI_THEMES: "all" })).toBe("all");
    expect(themesShape("serve", { NGFXE_UI_THEMES: "default" })).toBe("default");
    expect(themesShape("build", { NGFXE_UI_THEMES: "" })).toBe("default");
    expect(() => themesShape("build", { NGFXE_UI_THEMES: "some" })).toThrow(/the shapes are default and all/);
  });
});

describe("the themes' folder", () => {
  it("holds every theme but the default, scoped, its fonts and their licences beside it, and the loader", async () => {
    const { files, loader } = await themeFiles(await sources());
    const paths = files.map((f) => f.path);
    expect(loader).toMatch(/^loader\.[0-9a-f]{10}\.js$/);
    expect(paths).toContain(loader);
    expect(paths.some((p) => p.startsWith("default/"))).toBe(false);
    const sheet = paths.find((p) => /^probe\/theme\.[0-9a-f]{10}\.css$/.test(p));
    expect(sheet).toBeDefined();
    const css = String(files.find((f) => f.path === sheet)?.bytes);
    expect(css).toContain(':root[data-ui-theme="probe"][data-ui-theme="probe"] {');
    expect(css).toContain('src: url("fonts/geist-latin-wght-normal.woff2")');
    expect(paths).toContain("probe/fonts/geist-latin-wght-normal.woff2");
    // each font package's licence beside its files, once: the SIL Open Font License's text
    const licences = paths.filter((p) => p.endsWith(".LICENSE.txt"));
    expect(licences.sort()).toEqual(["probe/fonts/geist-mono.LICENSE.txt", "probe/fonts/geist.LICENSE.txt"]);
    for (const l of licences)
      expect(String(files.find((f) => f.path === l)?.bytes)).toContain("SIL OPEN FONT LICENSE Version 1.1");
    const source = String(files.find((f) => f.path === loader)?.bytes);
    expect(source).toContain("globalThis.__ngfxeThemes");
    expect(source).not.toMatch(/^import /m);
    // the default first, with no stylesheet of its own; no font named in the loader: a theme's fonts are its sheet's
    expect(source).toContain('const THEMES = [{"id":"default","name":');
    expect(source).not.toMatch(/\.woff2?\b/);
  });

  it("names a font file's package", () => {
    expect(packageOf("@fontsource-variable/geist/files/x.woff2")).toBe("@fontsource-variable/geist");
    expect(packageOf("some-font/files/x.woff2")).toBe("some-font");
  });
});

const g = globalThis as Record<string, unknown>;
const before = { document: g.document, localStorage: g.localStorage, location: g.location };
const cleanups: (() => void)[] = [];
afterAll(() => {
  Object.assign(g, before);
  for (const c of cleanups) c();
});

/** The loader run on a page of the test's own (the page's globals its own until the next run): what it added to the
 *  head, the hook it registered, the theme put on. */
async function runLoader(source: string, page: { stored?: string; address?: string }) {
  const added: { rel: string; href: string; fire: (e: "load" | "error") => void }[] = [];
  const kept = new Map<string, string>(page.stored === undefined ? [] : [["ngfxe.ui-theme", page.stored]]);
  let put: string | null = null;
  g.document = {
    createElement: () => {
      const handlers: Record<string, () => void> = {};
      const link = {
        rel: "",
        href: "",
        dataset: {},
        addEventListener: (e: string, f: () => void) => {
          handlers[e] = f;
        },
        remove: () => undefined,
        fire: (e: "load" | "error") => handlers[e]?.(),
      };
      return link;
    },
    head: { append: (l: (typeof added)[number]) => added.push(l) },
    documentElement: {
      setAttribute: (_: string, v: string) => {
        put = v;
      },
    },
  };
  g.localStorage = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => kept.set(k, v) };
  g.location = { href: page.address ?? "https://example.invalid/app/" };
  delete g.__ngfxeThemes;
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-loader-"));
  try {
    const file = join(dir, "loader.js");
    writeFileSync(file, source);
    await import(`${pathToFileURL(file).href}?run=${String(Math.random())}`);
    const hook = g.__ngfxeThemes as {
      themes: { id: string; name: string; stage: unknown; fonts: string[] }[];
      load: (id: string) => Promise<void>;
    };
    return { added, hook, kept, theme: () => put };
  } finally {
    cleanups.push(() => {
      rmSync(dir, { recursive: true, force: true });
    });
  }
}

describe("the loader", () => {
  it("fetches nothing on the default's page, and a chosen theme's stylesheet alone, once", async () => {
    const { files, loader } = await themeFiles(await sources());
    const source = String(files.find((f) => f.path === loader)?.bytes);

    // nothing kept, nothing asked: the default, and not a byte fetched for any other theme
    const quiet = await runLoader(source, {});
    expect(quiet.added).toEqual([]);
    expect(quiet.hook.themes.map((t) => t.id)).toEqual(["default", "probe"]);
    // every entry carries its theme's stage rule, the default's too (the app reads the running theme's), and its
    // fonts' names (the app's credits name those of the themes its build carries)
    expect(quiet.hook.themes).toEqual([
      {
        id: "default",
        name: "Monolith",
        stage: { default: "minimal", lights: ["RH-37"] },
        fonts: ["Geist", "Geist Mono"],
      },
      { id: "probe", name: "Probe", stage: { default: "dynamic", lights: [] }, fonts: ["Geist", "Geist Mono"] },
    ]);
    expect((await runLoader(source, { stored: "default" })).added).toEqual([]);
    expect((await runLoader(source, { address: "https://example.invalid/app/?theme=default" })).added).toEqual([]);
    expect((await runLoader(source, { stored: "gone" })).added).toEqual([]);

    // the theme the device kept: its stylesheet alone (its fonts are the sheet's, fetched for the words that need
    // them), and the theme on the page once it is in
    const kept = await runLoader(source, { stored: "probe" });
    expect(kept.added.map((l) => l.href)).toEqual([expect.stringMatching(/\/probe\/theme\.[0-9a-f]{10}\.css$/)]);
    expect(kept.theme()).toBeNull();
    kept.added[0]?.fire("load");
    await Promise.resolve();
    expect(kept.theme()).toBe("probe");

    // the address's, kept from then on; asked again, the same stylesheet, not a second
    const asked = await runLoader(source, { address: "https://example.invalid/app/?theme=probe" });
    expect(asked.kept.get("ngfxe.ui-theme")).toBe("probe");
    const again = asked.hook.load("probe");
    expect(asked.added.length).toBe(1);
    asked.added[0]?.fire("load");
    await again;
    await expect(asked.hook.load("nothing")).rejects.toThrow(/no theme nothing/);
  });

  it("passes over a theme kept that the build has not (Vernier, since removed): the default, nothing fetched", async () => {
    // the build's own themes, as its folders beside the tokens give them
    const real = await Promise.all(themeFolders().map(async (folder) => ({ folder, theme: await loadTheme(folder) })));
    const { files, loader } = await themeFiles(real);
    const source = String(files.find((f) => f.path === loader)?.bytes);
    const page = await runLoader(source, { stored: "vernier" });
    expect(page.hook.themes.map((t) => t.id)).toEqual(["default"]);
    expect(page.added).toEqual([]);
    expect(page.theme()).toBeNull();
    // the word kept left as it is: the page's next choice is its only writer
    expect(page.kept.get("ngfxe.ui-theme")).toBe("vernier");
  });
});

describe("the page", () => {
  it("gains the loader's tag before its own first script, and nothing else", () => {
    const html = '<head>\n    <meta charset="utf-8" />\n    <script type="module" src="./main.js"></script>\n  </head>';
    const out = withLoader(html, "loader.0123456789.js");
    expect(out).toBe(
      '<head>\n    <meta charset="utf-8" />\n    ' +
        loaderTag("loader.0123456789.js") +
        '\n    <script type="module" src="./main.js"></script>\n  </head>',
    );
    expect(withoutLoader(out)).toBe(html);
    expect(withoutLoader(html)).toBeNull();
    expect(withoutLoader(withLoader(out, "loader.9876543210.js"))).toBeNull();
    // a page with no script of its own: the tag before the head's end
    const bare = "<head>\n    <title>x</title>\n  </head>\n  <body></body>";
    const withTag = withLoader(bare, "loader.0123456789.js");
    expect(withTag).toContain(`${loaderTag("loader.0123456789.js")}\n  </head>`);
    expect(withoutLoader(withTag)).toBe(bare);
  });
});
