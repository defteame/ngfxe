// SPDX-License-Identifier: MPL-2.0
// The diagnostics collector (`../src/diag/collector.ts`) beside the app's page, where `diagOn` says so. It is bundled
// on its own as `diag/collector.<hash>.js`, sharing no chunk with the app, so the app's files stay the release's byte
// for byte; `index.html` gets one tag before its own script. A release's shape has neither (`@ngfxe/ui-tokens`'s
// `test/shapes.mjs` checks it). On the development server the tag names the collector's source, which Vite serves. The
// collector runs only where the page's environment names diagnostics (dev and local stacks, never prod).

import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { build, type Plugin, type ResolvedConfig } from "vite";

import { themesShape } from "../../../../shared/libs/ui/ngfxe-ui-tokens/src/vite.ts";

const APP = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ENTRY = join(APP, "src", "diag", "collector.ts");

/** The variable that turns the collector on in any shape (`xtask web build --diag`). */
export const DIAG_VARIABLE = "NGFXE_UI_DIAG";

/** Whether the page carries the collector: when the variable is `on`; when it is unset or empty, on the development
 *  server and in the development shape (every theme, `NGFXE_UI_THEMES=all`). */
export function diagOn(command: "serve" | "build", env: NodeJS.ProcessEnv = process.env): boolean {
  const v = env[DIAG_VARIABLE];
  if (v === "on") return true;
  if (v !== undefined && v !== "") throw new Error(`${DIAG_VARIABLE}=${v}: "on", or unset for the shape's own`);
  return command === "serve" || themesShape(command, env) === "all";
}

/** The collector's tag, as the page's `index.html` carries it in the development shape. */
export function collectorTag(src: string): string {
  return `<script type="module" src="${src}"></script>`;
}

/** The page with the collector's tag, on a line of its own before its own first script. */
export function withCollector(html: string, src: string): string {
  const at = html.search(/<script\b/);
  if (at < 0) throw new Error("diag: the page has no script for the collector's tag to stand before");
  const indent = /[ \t]*$/.exec(html.slice(0, at))?.[0] ?? "";
  return `${html.slice(0, at)}${collectorTag(src)}\n${indent}${html.slice(at)}`;
}

/** The build's commit, short, where git answers (else none). */
function commit(): string {
  try {
    return execFileSync("git", ["rev-parse", "--short=12", "HEAD"], { cwd: APP, encoding: "utf8" }).trim();
  } catch {
    return "";
  }
}

/** The collector bundled on its own: its file's name and its code. */
async function bundle(): Promise<{ name: string; code: string }> {
  const version = (JSON.parse(readFileSync(join(APP, "package.json"), "utf8")) as { version?: string }).version ?? "";
  const out = await build({
    configFile: false,
    root: APP,
    logLevel: "warn",
    define: {
      __NGFXE_DIAG_VERSION__: JSON.stringify(version),
      __NGFXE_DIAG_COMMIT__: JSON.stringify(commit()),
      // a library's build leaves this to its user; React, which the kit's frame imports, reads it as it loads
      "process.env.NODE_ENV": JSON.stringify("production"),
    },
    build: {
      write: false,
      target: "es2023",
      minify: true,
      sourcemap: false,
      lib: { entry: ENTRY, formats: ["es"], fileName: "collector" },
      rollupOptions: { output: { inlineDynamicImports: true } },
    },
  });
  const outputs = (Array.isArray(out) ? out : [out]) as { output?: { type: string; code?: string }[] }[];
  const chunk = outputs.flatMap((o) => o.output ?? []).find((o) => o.type === "chunk");
  if (chunk?.code === undefined) throw new Error("diag: the collector's bundle made no chunk");
  if (chunk.code.includes("process.env")) throw new Error("diag: the collector reads process.env, which no page has");
  const hash = createHash("sha256").update(chunk.code).digest("hex").slice(0, 10);
  return { name: `collector.${hash}.js`, code: chunk.code };
}

/** The Vite plugin. */
export function diag(): Plugin {
  let config: ResolvedConfig | null = null;
  let made: Promise<{ name: string; code: string }> | null = null;
  const make = () => (made ??= bundle());
  const on = () => config !== null && diagOn(config.command);
  return {
    name: "ngfxe-diag",
    configResolved(c) {
      config = c;
    },
    transformIndexHtml: {
      order: "post",
      async handler(html, ctx) {
        // the app's own page alone (not the access link's, `pass/`)
        if (!on() || config === null || ctx.path !== "/index.html") return html;
        if (config.command === "serve") return withCollector(html, "/src/diag/collector.ts");
        return withCollector(html, `./diag/${(await make()).name}`);
      },
    },
    async closeBundle() {
      if (!on() || config?.command !== "build") return;
      const { name, code } = await make();
      const dir = join(resolve(config.root, config.build.outDir), "diag");
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, name), code);
    },
  };
}
