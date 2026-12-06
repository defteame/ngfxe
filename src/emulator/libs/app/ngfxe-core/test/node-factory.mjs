// SPDX-License-Identifier: MPL-2.0
// The browser's factory module under Node, no browser: the module `cargo xtask web` built (`ngfxe_web_factory.js` at
// the build's root) given a person's installer alone, as the factory's worker gives it (`build(build, variant, names,
// files, progress)`). The in-browser build's first stage runs an FBUS script on the module's session, as the native
// factory's does. One line: the image built, or why not (exit 1).
//
//   node node-factory.mjs DIST BUILD INSTALLER
import { readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";

const [dist, build, installer] = process.argv.slice(2);
const glue = await import(pathToFileURL(join(dist, "ngfxe_web_factory.js")).href);
glue.initSync({ module: readFileSync(join(dist, "ngfxe_web_factory_bg.wasm")) });
const stages = [];
try {
  const out = glue.build(
    build,
    undefined,
    [basename(installer)],
    [new Uint8Array(readFileSync(installer))],
    (stage) => {
      if (stages.at(-1) !== stage) stages.push(stage);
    },
  );
  console.log(
    `${build} built: ${out.die_rel}, ${out.die.length} B, sha256 ${out.sha256}; stages: ${stages.join("; ")}`,
  );
} catch (e) {
  console.log(`${build} not built: ${e}; stages: ${stages.join("; ")}`);
  process.exit(1);
}
