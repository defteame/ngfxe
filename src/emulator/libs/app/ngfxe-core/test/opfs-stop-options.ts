// SPDX-License-Identifier: MPL-2.0
// What is kept with a phone as it stops is in the listing that ends the stop: the web core under Node on the OPFS
// stand-in (test/opfs.ts), two phones made of the image, the first run for a moment, then its options changed and the
// phone closed at once (`remember`, `close`: what a page's Stop sends for a change that waited for a restart, or for a
// slider moved just before). A page starts the phone again with the options of the first listing after the close, and
// the start writes them: a listing made before the change was written would lose it. Prints one JSON line; exits 0 when
// it passed.
//
//   node opfs-stop-options.ts --wasm DIR --image FILE

import type { Model } from "../src/generated/protocol.ts";
import { finish, opt, ranAMoment, runnableImage, startNodeCore } from "./node-core.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const wasm = opt("--wasm");
const image = opt("--image");
if (!wasm || !image) {
  console.error("usage: node opfs-stop-options.ts --wasm DIR --image FILE");
  process.exit(2);
}

/** The change: how strongly the display's glass shows, percent (100 unless changed). */
const STRENGTH = 50;
/** How long the listing may take, on any computer, ms. */
const MOST_MS = 60_000;

installOpfs(new Map());
const core = await startNodeCore(wasm, { store: "opfs" });
const result: Record<string, unknown> = { ok: false };

try {
  result.storage = (await core.ready()).storage;
  const row = await runnableImage(core, image);
  const options = { ...row.options, sound: false, keep_state: true };
  const key = await core.makePhone(row.key, "Changed at its stop", options, "hle");
  // the listing is not done with the first phone's folder: another follows
  await core.makePhone(row.key, "Listed after it", options, "hle");
  await ranAMoment(core, key, options, true);

  const first = new Promise<Model | null>((ok) => {
    const off = core.on("library", (m) => {
      off();
      ok(m);
    });
    setTimeout(() => {
      ok(null);
    }, MOST_MS);
  });
  core.remember(key, { ...options, lcd_strength: STRENGTH });
  core.close();
  const strength = (m: Model | null) => m?.options.find(([k]) => k === key)?.[1].lcd_strength ?? null;
  const listed = strength(await first);
  const later = strength(await core.refresh());
  const file = opfsFiles().get(`ngfxe/phones/${key.slice("phone:".length)}/options.toml`);
  const written = /^lcd_strength\s*=\s*(\d+)/m.exec(new TextDecoder().decode(file ?? new Uint8Array(0)))?.[1] ?? null;
  result.before = options.lcd_strength;
  result.listed = listed;
  result.later = later;
  result.written = written;
  const checks = {
    changed: options.lcd_strength !== STRENGTH,
    listed_at_once: listed === STRENGTH,
    listed_later: later === STRENGTH,
    written: written === String(STRENGTH),
  };
  result.checks = checks;
  result.ok = Object.values(checks).every(Boolean);
} catch (e) {
  result.error = e instanceof Error ? (e.stack ?? e.message) : String(e);
}
finish(result, core);
