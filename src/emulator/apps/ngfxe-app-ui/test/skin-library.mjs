// SPDX-License-Identifier: MPL-2.0
// The `skin-library` scene for both drivers (e2e.mjs in the browser, desktop-e2e.mjs in the desktop app): the Skins
// page from Home's bar; a package imported (`--skin`), exported, deleted, the export imported and exported again, the
// same bytes; a built-in package duplicated (the copy's offered id), its export holding the built-in pictures' bytes as
// the page serves them, and the copy's own round trip. Files come in and go out by the host's ways (`host`:
// `importFrom(path)`, `exportOf(id)` → the exported file's bytes, and for the editor's scenes `savedAs(suffix, act)` →
// the file `act` saved, `{ bytes, to, asked }`: `to` where the host's save dialog put it, null for a browser's
// download); the page is driven alike, every press by `press`.

import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inflateRawSync } from "node:zlib";

import { until } from "../../../../../tools/browser/cdp.mjs";
import { settledCentre } from "./drive.mjs";

const sha = (b) => createHash("sha256").update(b).digest("hex");

/** A press where the page has the element: outside a dialog (`inDialog` false) only once no dialog is left (a closing
 *  dialog's scrim fades over the whole page and takes any press meanwhile), and where the element itself is what the
 *  pointer finds at its centre, the layout still (`settledCentre`). */
export async function press(p, selector, text, inDialog = false) {
  if (!inDialog) {
    await until(
      () => p.eval(`!document.querySelector('[role="dialog"], [role="alertdialog"]')`),
      30000,
      "no dialog left over the page",
    );
  }
  const at = await settledCentre(p, selector, text);
  await p.click(at.x, at.y);
}

/** A zip's members (a `.ngfxe-skin`): each name and its bytes, read through the central directory (stored or
 *  deflated, as `ngfxe-skin`'s writer makes them). */
export function zipMembers(buf) {
  let eocd = buf.length - 22;
  while (eocd >= 0 && buf.readUInt32LE(eocd) !== 0x06054b50) eocd--;
  if (eocd < 0) throw new Error("not a zip: no end of central directory");
  const count = buf.readUInt16LE(eocd + 10);
  let at = buf.readUInt32LE(eocd + 16);
  const out = new Map();
  for (let i = 0; i < count; i++) {
    if (buf.readUInt32LE(at) !== 0x02014b50) throw new Error("a broken central directory");
    const method = buf.readUInt16LE(at + 10);
    const size = buf.readUInt32LE(at + 20);
    const nameLen = buf.readUInt16LE(at + 28);
    const extra = buf.readUInt16LE(at + 30);
    const note = buf.readUInt16LE(at + 32);
    const local = buf.readUInt32LE(at + 42);
    const name = buf.toString("utf8", at + 46, at + 46 + nameLen);
    const data = local + 30 + buf.readUInt16LE(local + 26) + buf.readUInt16LE(local + 28);
    const raw = buf.subarray(data, data + size);
    out.set(name, method === 0 ? Buffer.from(raw) : inflateRawSync(raw));
    at += 46 + nameLen + extra + note;
  }
  return out;
}

/** The scene: the page `p` at Home, `skin` the package to import, `host` the host's file ways. */
export async function skinLibrary(p, skin, host) {
  const card = (id) => `[data-skin-package="${id}"]`;
  const has = (id) => p.eval(`!!document.querySelector(${JSON.stringify(card(id))})`);
  const scratch = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-skins-"));
  const steps = [];
  try {
    await press(p, "button", "Skin editor");
    await until(() => p.eval(`!!document.getElementById("ngfxe-skins-h")`), 30000, "the library's page");
    // a package imported, exported, deleted, its export imported and exported again: the same bytes
    const before = await p.eval(
      `[...document.querySelectorAll("[data-skin-package]")].map((e) => e.dataset.skinPackage)`,
    );
    await host.importFrom(skin);
    const id = await until(
      () =>
        p.eval(`(() => {
          const was = new Set(${JSON.stringify(before)});
          return [...document.querySelectorAll("[data-skin-package]")].map((e) => e.dataset.skinPackage).find((i) => !was.has(i)) ?? null;
        })()`),
      60000,
      "the imported package in the library",
    );
    steps.push(`imported ${id}`);
    const roundTrip = async (pkg) => {
      const first = await host.exportOf(pkg);
      await press(p, `${card(pkg)} button[aria-label^="More for"]`, "");
      await press(p, '[role="menuitem"]', "Delete…", true);
      await press(p, '[role="alertdialog"] button', "Delete it", true);
      await until(async () => !(await has(pkg)), 60000, `${pkg} gone from the library`);
      const back = join(scratch, `${pkg}.ngfxe-skin`);
      writeFileSync(back, first);
      await host.importFrom(back);
      await until(() => has(pkg), 60000, `${pkg} back in the library`);
      const again = await host.exportOf(pkg);
      return { first: sha(first), again: sha(again), bytes: first.length, same: Buffer.compare(first, again) === 0 };
    };
    const imported = await roundTrip(id);
    steps.push(`${id}: exported, deleted, imported, exported: ${imported.same ? "the same bytes" : "DIFFERENT"}`);
    // a built-in package duplicated: its offered id, its pictures as the page serves them
    const builtIn = await p.eval(
      `document.querySelector('[aria-labelledby="ngfxe-skins-built-in"] [data-skin-package]')?.dataset.skinPackage ?? null`,
    );
    if (builtIn === null) throw new Error("no built-in package listed");
    await press(p, `${card(builtIn)} button`, "Duplicate");
    const offered = await until(
      () => p.eval(`document.querySelector('[role="dialog"] input[id$="-id"]')?.value ?? null`),
      30000,
      "the duplicate's dialog",
    );
    await press(p, '[role="dialog"] button[type="submit"]', "Duplicate", true);
    await until(() => has(offered), 60000, `the copy ${offered} in the library`);
    const zip = await host.exportOf(offered);
    const members = zipMembers(zip);
    const pictures = [];
    for (const [name, bytes] of members) {
      if (name === "skin.json") continue;
      const served = await p.eval(`(async () => {
        const r = await fetch(new URL(${JSON.stringify(`skins/${builtIn}/${name}`)}, document.baseURI));
        if (!r.ok) return null;
        const d = new Uint8Array(await crypto.subtle.digest("SHA-256", await r.arrayBuffer()));
        return [...d].map((b) => b.toString(16).padStart(2, "0")).join("");
      })()`);
      pictures.push({ name, same: served === sha(bytes) });
    }
    steps.push(`${offered}: ${String(pictures.length)} file(s), as served: ${String(pictures.every((x) => x.same))}`);
    const copy = await roundTrip(offered);
    steps.push(`${offered}: exported, deleted, imported, exported: ${copy.same ? "the same bytes" : "DIFFERENT"}`);
    return {
      ok:
        imported.same &&
        copy.same &&
        offered === `${builtIn}-copy` &&
        pictures.length > 0 &&
        pictures.every((x) => x.same),
      imported,
      duplicate: { from: builtIn, id: offered, pictures, round: copy },
      steps,
    };
  } catch (e) {
    return { ok: false, error: String(e?.message ?? e), steps };
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

/** The browser's file ways: the page's picker (its input, `#ngfxe_skin`), and a download caught in `dl`'s folder. */
export function browserHost(p, dl) {
  return {
    importFrom: (path) => p.setFiles("ngfxe_skin", [path]),
    exportOf: async (id) => {
      await press(p, `[data-skin-package="${id}"] button`, "Export");
      const file = await dl.wait(`${id}.ngfxe-skin`);
      const bytes = readFileSync(file);
      rmSync(file, { force: true });
      return bytes;
    },
    // a file `act` saves: the browser's download, its place none of the page's (no dialog asked)
    savedAs: async (suffix, act) => {
      await act();
      const file = await dl.wait(suffix);
      const bytes = readFileSync(file);
      rmSync(file, { force: true });
      return { bytes, to: null, asked: [] };
    },
  };
}
