// SPDX-License-Identifier: MPL-2.0
// A phone's own files in the browser's core, under Node (tests/tests/web_core.rs runs it): a phone made of `--die`, run,
// its files listed from its flash while it runs and once it is stopped, its Java apps with their icons, a file's bytes, one
// file and all of them saved; `--zip FILE` keeps the last, for the caller to hold to the native reader's. Prints one JSON
// line: what it saw, and whether it was right. `--dsp lle` runs the phone's own DSP code (the LLE module), which the 5140
// and the 3220 need.

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

import type { CoreEvents } from "../src/api.ts";
import type { FilesView } from "../src/generated/protocol.ts";
import { finish, madePhone, opt, startNodeCore } from "./node-core.ts";

const wasm = opt("--wasm") ?? "";
const die = opt("--die") ?? "";
const dsp = opt("--dsp") === "lle" ? "lle" : "hle";
const core = await startNodeCore(wasm, { dsp });
const ready = await core.ready();
const views: FilesView[] = [];
core.on("files", (v) => views.push(v));
const downloads: CoreEvents["download"][] = [];
core.on("download", (d) => downloads.push(d));

/** The next listing that is there, or failed. */
async function listed(after = views.length): Promise<FilesView> {
  for (let i = 0; i < 1200; i++) {
    const v = views.slice(after).find((x) => x.state === "ready" || x.state === "failed");
    if (v) return v;
    await new Promise((ok) => setTimeout(ok, 50));
  }
  throw new Error(`no listing: ${JSON.stringify(views.map((v) => v.state))}`);
}
const sha = async (b: Blob) =>
  createHash("sha256")
    .update(new Uint8Array(await b.arrayBuffer()))
    .digest("hex");
/** A listing as it is compared: where each file is, how long, its sum, its marks. */
const rows = (v: FilesView) =>
  v.files.map((f) => [f.folder.join("/"), f.name, f.size, f.crc, f.kind, f.group, f.marks]);

const p = await madePhone(core, die, "Files", { keep_state: true });
await core.open(p.key, { ...p.options, sound: false, keep_state: true });
core.command({ cmd: "full_speed", on: true });
await new Promise((ok) => setTimeout(ok, 4000));

// running: its flash handed over at a write of its kept state
let t = performance.now();
core.openFiles("");
const running = await listed(0);
const openMs = Math.round(performance.now() - t);
const first = running.files.find((f) => f.group === "photos" || f.group === "pictures");
if (!first) throw new Error(`no picture listed: ${JSON.stringify(running)}`);
const bytes = await core.fileBytes("", first.id);
// a picture inside an app's JAR
const apps = running.apps ?? [];
const icons = await Promise.all(
  apps
    .flatMap((a) => (a.icon ? [a.icon] : []))
    .map(async (i) => {
      const b = await core.fileBytes("", i.id);
      const head = Buffer.from(await b.arrayBuffer()).toString("latin1", 1, 4);
      return b.type === "image/png" && b.size === i.size && head === "PNG";
    }),
);
const one = await core.saveFiles("", [first.id]);
t = performance.now();
const all = await core.exportFiles("", {
  groups: ["photos", "pictures", "sounds", "music", "apps", "themes", "messages", "other"],
  prebuilt: true,
});
const exportMs = Math.round(performance.now() - t);
// again, now
const n = views.length;
await new Promise((ok) => setTimeout(ok, 2500));
core.refreshFiles("");
const again = await listed(n);
core.closeFiles("");

// stopped: its flash as it was kept
const closed = new Promise<void>((ok) => {
  const off = core.on("state", (e) => {
    if (e.state !== "closed") return;
    off();
    ok();
  });
});
core.close();
await closed;
await core.refresh();
const m = views.length;
core.openFiles(p.key);
const stopped = await listed(m);
const same = JSON.stringify(rows(stopped)) === JSON.stringify(rows(again));
const zip = downloads.at(-1);
const out = opt("--zip");
if (out && zip) {
  const { writeFileSync } = await import("node:fs");
  writeFileSync(out, new Uint8Array(await zip.blob.arrayBuffer()));
}
const result = {
  ok:
    ready.capabilities.includes("phone_files") &&
    running.state === "ready" &&
    running.source === "kept" &&
    running.prebuilt &&
    running.files.length > 50 &&
    running.files.every((f) => f.marks.includes("prebuilt")) &&
    bytes.size === first.size &&
    apps.length > 2 &&
    apps.every((a) => a.files.length === 2 && a.marks.includes("prebuilt") && a.vendor !== undefined) &&
    icons.length > 1 &&
    icons.every(Boolean) &&
    one.files === 1 &&
    downloads[0]?.name === one.name &&
    (await sha(bytes)) === (await sha(downloads[0].blob)) &&
    all.files === running.files.length &&
    (all.left_out ?? []).length === 0 &&
    stopped.state === "ready" &&
    same,
  openMs,
  exportMs,
  files: running.files.length,
  card: (await core.library()).phones.find((x) => x.key === p.key)?.files,
  first: [first.folder, first.name, first.size, first.time, first.marks],
  apps: apps.map((a) => [a.name, a.version, a.kind, a.size, a.icon?.size]),
  one: [one.name, one.bytes],
  all: [all.name, all.files, all.bytes, zip?.blob.size, all.left_out],
  stopped: [stopped.state, stopped.source, stopped.files.length, stopped.at, stopped.error],
  same,
  die: readFileSync(die).length,
};
finish(result, core);
