// SPDX-License-Identifier: MPL-2.0
// `npm run deps`: every dependency of a workspace package is pinned to an exact version (`*`, `workspace:` and `file:`
// aside), and the UIs' layers hold (`@ngfxe/ui-kit/lint/layers`), each exception below with its reason. Licences:
// `cargo xtask npm licences`.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { checkLayers, checkPackages } from "@ngfxe/ui-kit/lint/layers";

// the npm workspace's root, five folders up
const web = join(import.meta.dirname, "..", "..", "..", "..", "..");
const problems = [];

for (const dir of JSON.parse(readFileSync(join(web, "package.json"), "utf8")).workspaces) {
  const manifest = join(web, dir, "package.json");
  if (!existsSync(manifest)) continue;
  const m = JSON.parse(readFileSync(manifest, "utf8"));
  for (const kind of ["dependencies", "devDependencies", "optionalDependencies", "peerDependencies"]) {
    for (const [dep, want] of Object.entries(m[kind] ?? {})) {
      const workspace = want === "*" || want.startsWith("workspace:") || want.startsWith("file:");
      if (!workspace && !/^\d+\.\d+\.\d+(-[\w.]+)?$/.test(want))
        problems.push(`${m.name}: ${kind} ${dep}@${want} is not pinned to an exact version`);
    }
  }
}

/** The UIs whose layers are held, and the imports their rules allow there, each with its reason. */
const UIS = [
  {
    name: "the emulator's UI",
    root: join(web, "src/emulator/apps/ngfxe-app-ui"),
    exceptions: [
      {
        from: "core/gate.ts",
        to: "pass/code.ts",
        // so the page that sets the cookie and the app that renews it read one module
        why: "the access code's cookie, emitted with the access link's page",
      },
      {
        from: "core/env.ts",
        to: "pass/code.ts",
        // env.json's gate and pass/gate.json are rendered from one source
        why: "the gate's form and its cookie, read as the access link's page reads them",
      },
      {
        from: "core/mockOutlines.ts",
        to: "model/skin/ring.ts",
        // the demo core has no skin crate to draw its rings (path data and chord ring), so it uses the page's port of
        // that drawing
        why: "the demo core draws its packages' rings as a core's skin crate does, by the page's port of the drawing",
      },
    ],
  },
  { name: "the firmware studio's UI", root: join(web, "src/firmware-tools/apps/ngfxe-fw-studio-ui"), exceptions: [] },
  {
    name: "the catalog browser's UI",
    root: join(web, "src/product-catalog/apps/ngfxe-catalog-browser"),
    exceptions: [],
  },
];
const layered = [];
for (const ui of UIS) {
  const { files, problems: found } = checkLayers(ui.root, ui.exceptions);
  for (const [kind, file, what] of found) problems.push(`${ui.name}: ${kind}: ${file}: ${what}`);
  layered.push(`${ui.name} ${files} files`);
}

// the workspace's packages: no app imports an app, the kit keeps its tiers and holds no ngfxe content (what every app
// shows alike is @ngfxe/brand's)
const packaged = checkPackages(web, []);
for (const [kind, file, what] of packaged.problems) problems.push(`packages: ${kind}: ${file}: ${what}`);

for (const p of problems) console.error(`deps: ${p}`);
console.log(
  `deps: the pins; the layers of ${layered.join(" and ")}; ${packaged.packages} packages, the apps apart, the kit's tiers and no ngfxe content in the kit; ${problems.length} problem(s)`,
);
process.exit(problems.length === 0 ? 0 : 1);
