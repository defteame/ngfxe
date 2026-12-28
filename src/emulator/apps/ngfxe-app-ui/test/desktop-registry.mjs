// SPDX-License-Identifier: MPL-2.0
// ngfxe's public registry in the desktop app, for `cargo xtask release images` (`docs/guide/releasing.md`): a release's
// program, its data fresh, asked as a person asks it. The banner on a model's page turns the registry on. Every image
// of `--ids` is then listed and no other, and each one's Start downloads it and opens the new phone's dialog with it.
// No phone is started, so nothing sounds. The page is driven over WebView2's DevTools
// (../../../../../tools/browser/cdp.mjs). One JSON line of findings; exit 0 when every image came.
//
//   node test/desktop-registry.mjs --exe PATH --ids ID,ID,... [--shots DIR] [--port P]
//
// It uses the network: never part of the gate.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { attachPage, sleep, startWebView, until } from "../../../../../tools/browser/cdp.mjs";
import { clickImage, modelView, stateWhen, toHome, toModel, toReadyMade, transferEnd } from "./drive.mjs";

const { values: opt } = parseArgs({
  options: {
    exe: { type: "string" },
    ids: { type: "string" },
    shots: { type: "string" },
    port: { type: "string", default: "9481" },
  },
});
if (!opt.exe || !opt.ids) {
  console.error("usage: node test/desktop-registry.mjs --exe PATH --ids ID,ID,... [--shots DIR] [--port P]");
  process.exit(2);
}
const want = opt.ids.split(",").sort();
const port = Number(opt.port);
const findings = { listed: 0, missing: [], more: [], fetched: 0, failed: [] };

/** Each image of `want` fetched by its Start, from its model's page to the new phone's dialog, and back Home. */
async function fetchAll(p, listed) {
  for (const id of want.filter((x) => listed.includes(x))) {
    try {
      await toReadyMade(p, id);
      await clickImage(p, id, "Start");
      const { end } = await transferEnd(p, id, `${id} fetched`);
      if (end.kind !== "done") throw new Error(JSON.stringify(end));
      await stateWhen(p, (s) => s.flow.configuring && s.flow.image !== null, 60000, `${id}'s new phone dialog`);
      findings.fetched++;
      console.error(`desktop-registry: ${id} fetched`);
    } catch (e) {
      findings.failed.push(`${id}: ${e.message}`);
    }
    await toHome(p);
  }
}

if (opt.shots) mkdirSync(opt.shots, { recursive: true });
const app = startWebView(opt.exe, [], { port });
let p = null;
const shot = async (name) => {
  if (!opt.shots || !p) return;
  const { data } = await p.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(opt.shots, `${name}.png`), Buffer.from(data, "base64"));
};
try {
  p = await attachPage(port, "http://tauri.localhost", { ms: 60000 });
  await stateWhen(p, (s) => s.phase === "ready" && !s.model.scanning, 60000, "Home");
  // the banner stands on a model's page: the first of Home's gallery
  const product = await until(
    () => p.eval(`document.querySelector("button[data-product]")?.dataset.product ?? null`),
    60000,
    "Home's gallery",
  );
  await toModel(p, product);
  await modelView(p, "image");
  await until(
    () =>
      p.eval(`(() => { const b = document.querySelector("[data-registry-enable]"); if (b) b.click(); return !!b; })()`),
    30000,
    "the banner's Enable",
  );
  await stateWhen(p, (s) => !s.images.off && !s.images.loading && s.images.rows.length > 0, 60000, "the list").catch(
    () => null,
  );
  // a part may come after the index's own entries
  await sleep(2000);
  const { images } = await stateWhen(p, (s) => !s.images.loading, 60000, "the whole list");
  const listed = images.rows.map((r) => r.id);
  findings.listed = listed.length;
  findings.missing = want.filter((id) => !listed.includes(id));
  findings.more = listed.filter((id) => !want.includes(id));
  if (images.error) findings.error = images.error;
  await shot("listed");
  await fetchAll(p, listed);
} catch (e) {
  findings.error = e.message;
  await shot("failed").catch(() => null);
}
await p?.close();
app.proc.kill();
await Promise.race([app.exited, sleep(10000)]);
const ok = findings.fetched === want.length && findings.listed === want.length && !findings.error;
console.log(JSON.stringify({ ...findings, ok }));
process.exit(ok ? 0 : 1);
