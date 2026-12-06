// SPDX-License-Identifier: MPL-2.0
// The themes in a page's build (`NGFXE_UI_THEMES`). A page's Vite config lists `themes()`, which does nothing in the
// release's shape (`default`: the default theme alone, in the page's stylesheet). In the development shape (`all`) it
// lays every other theme beside the page after the bundle is written, so the page's own files are the release's byte
// for byte:
//
// - `themes/<id>/theme.<hash>.css`: the theme scoped under `[data-ui-theme="<id>"]` (`./compile.ts`), its fonts in
//   `themes/<id>/fonts/` with each font package's licence beside them (`<package>.LICENSE.txt`), since the page's
//   notices list only the default theme's fonts;
// - `themes/loader.<hash>.js`: a script with no import that registers the themes through the kit's hook
//   (`globalThis.__ngfxeThemes`: ids, names, stage defaults, font names, and `load(id)`, which adds a theme's
//   stylesheet once), and starts loading the theme this device kept (`ngfxe.ui-theme`) or the address names
//   (`?theme=<id>`) before the page's own script runs;
// - one tag in `index.html`, the loader's, before the page's own script.
//
// The development server does the same from memory. Both use the release's shape unless every theme is asked for by
// name (`NGFXE_UI_THEMES=all`), so no page a person is given offers a theme the release does not ship. Only `themes/`
// and that tag differ between the shapes (`../test/shapes.mjs` checks it). The PWA keeps no theme at install; a chosen
// theme is kept when first fetched.

import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";

import type { Plugin, ResolvedConfig } from "vite";

import { compileTheme, fontNames } from "./compile.ts";
import { loadTheme, themeFolders } from "./gen.ts";
import { UI_THEME_KEY } from "./keys.ts";
import type { ThemeDefinition, ThemeStage } from "./theme.ts";

/** The build's shape: the default theme alone (a release's), or every theme (a development build's). */
export type ThemesShape = "default" | "all";

/** The variable that sets it (`xtask web build --themes`, the workflows). */
export const THEMES_VARIABLE = "NGFXE_UI_THEMES";

/** The shape asked for: the variable's, else the default theme alone, on the development server as in a build.
 *  `command` (serve or build) does not change the answer. */
export function themesShape(_command: "serve" | "build", env: NodeJS.ProcessEnv = process.env): ThemesShape {
  const v = env[THEMES_VARIABLE];
  if (v === "default" || v === "all") return v;
  if (v !== undefined && v !== "") throw new Error(`${THEMES_VARIABLE}=${v}: the shapes are default and all`);
  return "default";
}

/** A file of the themes' folder: its path under `themes/`, its bytes. */
interface ThemeFile {
  path: string;
  bytes: Uint8Array | string;
}

/** A package path (`@fontsource-variable/geist/files/x.woff2`) as a file, looked for from `from` upwards. */
function packageFile(src: string, from: string): string {
  for (let dir = from; ; dir = dirname(dir)) {
    const p = join(dir, "node_modules", src);
    if (existsSync(p)) return p;
    if (dirname(dir) === dir) throw new Error(`themes: ${src}: not found from ${from}`);
  }
}

/** The package a package path is in (`@fontsource-variable/geist` of `@fontsource-variable/geist/files/x.woff2`). */
export function packageOf(src: string): string {
  const parts = src.split("/");
  return (src.startsWith("@") ? parts.slice(0, 2) : parts.slice(0, 1)).join("/");
}

/** A package's licence text (`LICENSE`, `LICENCE`, `OFL.txt` or `COPYING`, any case, `.txt`, `.md` or none), looked
 *  for from `from` upwards; a theme cannot use a font package without one. */
function licenceOf(pkg: string, from: string): string {
  const dir = dirname(packageFile(`${pkg}/package.json`, from));
  const found = readdirSync(dir)
    .filter((n) => /^(licen[cs]e|ofl|copying)(\.(txt|md))?$/i.test(n))
    .sort();
  const first = found[0];
  if (first === undefined) throw new Error(`themes: ${pkg}: no licence file beside its fonts`);
  return found.map((n) => readFileSync(join(dir, n), "utf8")).join("\n\n");
}

/** A theme's package folder and its definition. */
export interface ThemeSource {
  folder: string;
  theme: ThemeDefinition;
}

/** The themes beside this package (`ngfxe-theme-<id>`), each with its folder. */
async function themeSources(): Promise<ThemeSource[]> {
  const out: ThemeSource[] = [];
  for (const folder of themeFolders()) out.push({ folder, theme: await loadTheme(folder) });
  return out;
}

const short = (bytes: Uint8Array | string) => createHash("sha256").update(bytes).digest("hex").slice(0, 10);

/** The themes' folder: every theme but the default, scoped, with its fonts and their licences, and the loader (for the
 *  themes beside this package, or those given). */
export async function themeFiles(given?: readonly ThemeSource[]): Promise<{ files: ThemeFile[]; loader: string }> {
  const files: ThemeFile[] = [];
  const entries: LoaderEntry[] = [];
  for (const { folder, theme } of given ?? (await themeSources())) {
    if (theme.id === "default") {
      entries.unshift({ id: theme.id, name: theme.name, stage: theme.stage, fonts: fontNames(theme) });
      continue;
    }
    const fonts: ThemeFile[] = [];
    const add = (path: string, bytes: () => Uint8Array | string) => {
      if (!fonts.some((x) => x.path === path)) fonts.push({ path, bytes: bytes() });
    };
    for (const face of theme.fonts)
      for (const f of face.files) {
        add(`${theme.id}/fonts/${basename(f.src)}`, () => readFileSync(packageFile(f.src, folder)));
        const pkg = packageOf(f.src);
        add(`${theme.id}/fonts/${basename(pkg)}.LICENSE.txt`, () => licenceOf(pkg, folder));
      }
    const css = compileTheme(theme, { scope: "scoped", fontUrl: (src) => `fonts/${basename(src)}` });
    const sheet = `${theme.id}/theme.${short(css)}.css`;
    files.push({ path: sheet, bytes: css }, ...fonts);
    entries.push({ id: theme.id, name: theme.name, stage: theme.stage, fonts: fontNames(theme), css: sheet });
  }
  const loader = loaderSource(entries);
  const name = `loader.${short(loader)}.js`;
  files.push({ path: name, bytes: loader });
  return { files, loader: name };
}

/** A theme as the loader has it: what the hook registers, and its stylesheet's path (none for the default). */
interface LoaderEntry {
  id: string;
  name: string;
  stage: ThemeStage;
  fonts: string[];
  css?: string;
}

/** The loader: a file of its own with no import, since the page's CSP allows no inline script. */
function loaderSource(themes: readonly LoaderEntry[]): string {
  return `// SPDX-License-Identifier: MPL-2.0
// A development build's other themes (written by @ngfxe/ui-tokens's Vite plugin): registered through the kit's hook,
// each theme's stylesheet added once when chosen; the theme this device kept, or the one the address names, on the page
// once its stylesheet is in.
const THEMES = ${JSON.stringify(themes)};
const here = new URL(".", import.meta.url);
const loading = new Map();
function load(id) {
  const t = THEMES.find((x) => x.id === id);
  if (t === undefined) return Promise.reject(new Error("no theme " + id));
  if (t.css === undefined) return Promise.resolve();
  let p = loading.get(id);
  if (p === undefined) {
    p = new Promise((ok, fail) => {
      const link = document.createElement("link");
      link.rel = "stylesheet";
      link.href = new URL(t.css, here).href;
      link.dataset.uiTheme = id;
      link.addEventListener("load", () => ok());
      link.addEventListener("error", () => {
        loading.delete(id);
        link.remove();
        fail(new Error("the theme " + id + " did not load"));
      });
      document.head.append(link);
    });
    loading.set(id, p);
  }
  return p;
}
globalThis.__ngfxeThemes = { themes: THEMES.map(({ id, name, stage, fonts }) => ({ id, name, stage, fonts })), load };
let wanted = null;
try {
  wanted = new URL(location.href).searchParams.get("theme");
  if (wanted !== null) localStorage.setItem(${JSON.stringify(UI_THEME_KEY)}, wanted);
  else wanted = localStorage.getItem(${JSON.stringify(UI_THEME_KEY)});
} catch {
  // a page with its site's data blocked: the default theme
}
if (wanted !== null && wanted !== "default" && THEMES.some((t) => t.id === wanted)) {
  load(wanted).then(
    () => document.documentElement.setAttribute("data-ui-theme", wanted),
    () => undefined,
  );
}
`;
}

/** The loader's tag, as the page's `index.html` carries it in the development shape. */
export function loaderTag(loader: string): string {
  return `<script type="module" src="./themes/${loader}"></script>`;
}

/** The page's `index.html` with the loader's tag on a line before its first script (or, with none, before the head's
 *  end). */
export function withLoader(html: string, loader: string): string {
  const script = html.indexOf("<script");
  const at = script >= 0 ? script : html.indexOf("</head>");
  if (at < 0) throw new Error("themes: the page has no script and no head for the loader's tag");
  const indent = html.slice(html.lastIndexOf("\n", at) + 1, at);
  return `${html.slice(0, at)}${loaderTag(loader)}\n${indent}${html.slice(at)}`;
}

/** The page as the release's build has it, with `withLoader`'s line taken out (`../test/shapes.mjs`); `null` if the
 *  page has no loader tag, or more than one. */
export function withoutLoader(html: string): string | null {
  const found = [
    ...html.matchAll(/<script type="module" src="\.\/themes\/loader\.[0-9a-f]{10}\.js"><\/script>\n[ \t]*/g),
  ];
  if (found.length !== 1 || found[0] === undefined) return null;
  const m = found[0];
  return html.slice(0, m.index) + html.slice(m.index + m[0].length);
}

/** The themes' plugin. */
export function themes(): Plugin {
  let config: ResolvedConfig | null = null;
  let shape: ThemesShape = "default";
  let made: Promise<{ files: ThemeFile[]; loader: string }> | null = null;
  const make = () => (made ??= themeFiles());
  return {
    name: "ngfxe-themes",
    configResolved(c) {
      config = c;
      shape = themesShape(c.command);
    },
    configureServer(server) {
      if (shape !== "all") return;
      server.middlewares.use((req, res, next) => {
        const path = (req.url ?? "").split("?")[0] ?? "";
        const at = path.indexOf("/themes/");
        if (at < 0) {
          next();
          return;
        }
        const rel = path.slice(at + "/themes/".length);
        void make().then(({ files }) => {
          const f = files.find((x) => x.path === rel);
          if (f === undefined) {
            next();
            return;
          }
          res.setHeader(
            "Content-Type",
            rel.endsWith(".css") ? "text/css" : rel.endsWith(".js") ? "text/javascript" : "font/woff2",
          );
          res.end(f.bytes);
        }, next);
      });
    },
    async transformIndexHtml(html, ctx) {
      // the development server's page only: a build's is rewritten after its bundle (`closeBundle`), so the bundle,
      // the worker's description of the build included, is the release's
      if (shape !== "all" || ctx.server === undefined) return html;
      if (!/[\\/]index\.html$/.test(ctx.filename) || /[\\/](try|pass)[\\/]/.test(ctx.filename)) return html;
      return withLoader(html, (await make()).loader);
    },
    async closeBundle() {
      if (shape !== "all" || config?.command !== "build") return;
      const out = resolve(config.root, config.build.outDir);
      const { files, loader } = await make();
      for (const f of files) {
        const p = join(out, "themes", f.path);
        mkdirSync(dirname(p), { recursive: true });
        writeFileSync(p, f.bytes);
      }
      const page = join(out, "index.html");
      writeFileSync(page, withLoader(readFileSync(page, "utf8"), loader));
      config.logger.info(`themes: every theme beside the page (${files.length} files under themes/)`);
    },
  };
}
