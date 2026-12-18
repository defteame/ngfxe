// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `card-export` scene: a phone instance's zip with a memory card in its folder, as another app exports one
// (`zip`: the trial made it, the die's phone with a 128 MB card holding a megabyte of music, the 32 MB card taken out
// before and a snapshot; `card`: the card's file; `out`: the one taken out), comes in by *Import phone instance…*. Its
// *Phone content…* over Home lists the card's folder beside the phone memory's, with how full the card is, and the card's
// file in it; *Export phone instance* from Home, with its history, gives a zip that holds both cards as they came and the
// snapshot. The page and the downloads are the harness's (`h`: e2e.mjs's `page` and `downloads`).
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

import { until } from "../../../../../tools/browser/cdp.mjs";
import { click, phoneMenu, pressTaken, state } from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

const sha = (b) => createHash("sha256").update(b).digest("hex");

/** The phone's folder in the zip the trial made, and so its key. */
const KEY = "phone:card-phone";

export async function cardExport(h, { zip, card, out }) {
  const { b, p, errors } = await h.page();
  const dl = await h.downloads(b);
  const seen = {};
  /** The overlay `sel` closed by Escape, and gone. */
  const escape = async (sel) => {
    for (const type of ["keyDown", "keyUp"])
      await p.send("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await until(() => p.eval(`!document.querySelector(${JSON.stringify(sel)}) || null`), 5000, `${sel} closed`);
  };
  try {
    await p.setFiles("ngfxe_instance", [zip]);
    const phone = await until(
      async () => {
        const x = await state(p);
        return x && !x.model.scanning ? (x.phones.find((ph) => ph.key === KEY) ?? null) : null;
      },
      120000,
      "the phone taken in",
    );
    seen.phone = { key: phone.key, name: phone.name, memory: phone.memory };
    await phoneMenu(p, phone.name, "Phone content…", { done: `!!document.querySelector("[data-files-dialog]")` });
    await until(
      () => p.eval(`document.querySelector("[data-files-read]")?.dataset.filesRead === "ready" || null`),
      120000,
      "the phone's files read",
    );
    // All files: the card's folder beside the phone memory's, how full it is, and its file
    await click(p, '[data-files-kind="all"]', "");
    seen.folders = await until(
      () =>
        p.eval(`(() => {
          const rows = [...document.querySelectorAll("li[data-folder]")].map((r) => ({ name: r.dataset.folder, words: r.textContent }));
          return rows.some((r) => r.name === "Memory card") ? rows : null;
        })()`),
      30000,
      "the card's folder",
    );
    await click(p, 'li[data-folder="Memory card"] [data-row]', "");
    await click(p, 'li[data-folder="Music files"] [data-row]', "");
    seen.files = await until(
      () =>
        p.eval(`(() => {
          const rows = [...document.querySelectorAll("li[data-file]")].map((r) => r.getAttribute("aria-label"));
          return rows.length > 0 ? rows : null;
        })()`),
      30000,
      "the card's files",
    );
    await escape("[data-files-dialog]");
    // the phone exported from Home: the card in its zip, the same bytes
    const handed = JSON.stringify((await state(p)).downloads);
    await phoneMenu(p, phone.name, "Export phone instance", {
      done: `!!document.querySelector("[data-export-instance]")`,
    });
    await pressTaken(p, "[data-export-instance-run]", "", {
      what: "Export phone instance's Export",
      taken: (s) => JSON.stringify(s?.downloads) !== handed || null,
      refusal: true,
    });
    const exported = await dl.wait(".zip");
    const entries = zipEntries(readFileSync(exported));
    const kept = entries.find((e) => e.name.endsWith("/media/upp.mmc"));
    const keptOut = entries.find((e) => e.name.endsWith("/media/upp.mmc.out"));
    seen.export = entries.map((e) => e.name);
    const row = seen.folders.find((f) => f.name === "Memory card");
    const checks = {
      taken_in: seen.phone.memory === true,
      card_beside_the_memory: seen.folders.some((f) => f.name !== "Memory card"),
      card_says_how_full: / of 128 MB used/.test(row?.words ?? ""),
      card_files_listed: seen.files.includes("Long.mp3"),
      export_holds_the_card: kept !== undefined,
      the_card_whole: kept !== undefined && sha(kept.data) === sha(readFileSync(card)),
      the_one_taken_out_whole: keptOut !== undefined && sha(keptOut.data) === sha(readFileSync(out)),
      the_snapshot_with_it: entries.some((e) => e.name.endsWith("/snapshots/snap-1.snap")),
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, seen, errors };
  } finally {
    dl.remove();
    await b.close();
  }
}
