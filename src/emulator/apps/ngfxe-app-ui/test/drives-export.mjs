// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `drives-export` scene: *Export all content…* of a phone with drives (a 7610 or a 6600; `--die`, on a page that
// offers the models still being brought up), nothing unticked, held to what *All files* saves of the same drives. A new
// phone instance runs until its own memory is made, is stopped, and gets two files on its memory card. Stopped, and then
// running: *Save all* of *All files* is one zip, the export another. The dialog's last row is the file system, ticked,
// with the letters of the drives; the export has a folder for each, as many files and bytes as the row says, and they are
// the files *Save all* has. A running phone writes its system's files meanwhile: what differs is counted, and what was
// left out is named in the README. The lists ticked (a new phone has one text message) are there each time. `seen` has
// the figures by drive.
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { click, clickSettled, menuSection, phoneMenu, powerOn, state, stop, untilMachine } from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

const sha = (b) => createHash("sha256").update(b).digest("hex");

/** How long a new phone runs until its own memory is made and quiet, ms of its own time. */
const MADE_MS = 90_000;
/** How long the kept phone runs before its files are taken, ms of its own time. */
const AGAIN_MS = 30_000;
/** The longest a wait takes on the wall, ms (the phone's own DSP code in a browser). */
const WALL_MS = 20 * 60_000;
/** The longest a save takes: a phone's files still being written are waited for a minute and a half. */
const SAVE_MS = 300_000;
const TOP = "File system";
const DRIVES = ["C", "E", "Z"];
/** The file of each list. */
const LISTS = {
  contacts: /^Contacts\.csv$/,
  messages: /^Messages\/Messages\.csv$/,
  calendar: /^(Calendar\.ics$|Notes\/)/,
  calls: /^Calls\/Calls\.csv$/,
};

/** The files of `zip` by drive: each one's path below its drive's letter, with its bytes' digest and length. `under`: the
 *  folder the letters are in. */
function byDrive(zip, under) {
  const out = Object.fromEntries(DRIVES.map((d) => [d, new Map()]));
  for (const { name, data } of zipEntries(zip)) {
    if (!name.startsWith(under) || name.endsWith("/")) continue;
    const [drive, ...path] = name.slice(under.length).split("/");
    out[drive]?.set(path.join("/"), { sha: sha(data), bytes: data.length });
  }
  return out;
}

const sums = (files) => ({ files: files.size, bytes: [...files.values()].reduce((n, f) => n + f.bytes, 0) });

/** What two saves of a drive have in common, and what they do not. */
function held(all, exported) {
  const names = [...new Set([...all.keys(), ...exported.keys()])];
  const same = names.filter((n) => all.get(n)?.sha === exported.get(n)?.sha);
  return {
    all: sums(all),
    exported: sums(exported),
    same: same.length,
    missing: names.filter((n) => !exported.has(n)),
    more: names.filter((n) => !all.has(n)),
    other: names.filter((n) => all.has(n) && exported.has(n) && !same.includes(n)),
  };
}

export async function drivesExport(h, { shots, files }) {
  if (files?.length !== 2) throw new Error("drives-export: --card-files PICTURE,TEXT");
  const { b, p, errors } = await h.page({ at: h.at, dsp: null });
  const dl = await h.downloads(b);
  const shot = async (name) => {
    if (!shots) return;
    await sleep(500);
    mkdirSync(shots, { recursive: true });
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `${name}.png`), Buffer.from(data, "base64"));
  };
  const escape = async (sel) => {
    for (const type of ["keyDown", "keyUp"])
      await p.send("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await until(() => p.eval(`!document.querySelector(${JSON.stringify(sel)}) || null`), 5000, `${sel} closed`);
  };
  const has = (sel, ms, what) =>
    until(() => p.eval(`!!document.querySelector(${JSON.stringify(sel)}) || null`), ms, what);
  const ran = async (ms) => {
    const from = (await state(p)).phone.guest_ms;
    await untilMachine(p, (s) => (s?.phone.guest_ms >= from + ms ? s : null), `${ms} ms of the phone's time`, {
      wall: WALL_MS,
    });
  };
  /** The next zip, and how long it took from `from`. */
  const zip = async (from) => {
    const file = await dl.wait(".zip", SAVE_MS);
    return { ms: Date.now() - from, bytes: readFileSync(file) };
  };
  /** The files shown saved whole by *All files*, then exported: `open` opens the dialog from there. */
  const both = async (name, open) => {
    await has('[data-files-read="ready"]', 180_000, "the phone's files read");
    await clickSettled(p, '[data-files-kind="all"]', "");
    await has("[data-save-all]", 60_000, "every drive's list");
    await shot(`${name}-all-files`);
    let from = Date.now();
    await click(p, "[data-save-all]", "");
    const all = await zip(from);
    await until(() => p.eval(`!document.querySelector("[data-files-saving]") || null`), 10_000, "the save's end");
    await open();
    await has('[data-export-dialog][aria-busy="false"] [data-export-kind="file_system"]', 60_000, "what to export");
    const row = await p.eval(`(() => {
      const boxes = [...document.querySelectorAll("[data-export-kind]")];
      const last = boxes.at(-1);
      return {
        kind: last.dataset.exportKind,
        ticked: last.getAttribute("aria-checked"),
        words: last.closest('[data-slot="check-row"]').textContent,
        note: document.querySelector("[data-not-included]").textContent,
        lists: boxes
          .filter((b) => b.dataset.exportKind.startsWith("list ") && b.getAttribute("aria-checked") === "true")
          .map((b) => b.dataset.exportKind.slice("list ".length)),
      };
    })()`);
    await shot(`${name}-export`);
    from = Date.now();
    await click(p, "[data-export-run]", "");
    const done = until(
      () => p.eval(`document.querySelector("[data-export-done]")?.textContent ?? null`),
      SAVE_MS,
      "the export's end",
    );
    const exported = await zip(from);
    const said = await done;
    await shot(`${name}-exported`);
    await escape("[data-export-dialog]");
    const [a, x] = [byDrive(all.bytes, ""), byDrive(exported.bytes, `${TOP}/`)];
    const entries = zipEntries(exported.bytes);
    const readme = entries.find((e) => e.name === "README.txt")?.data.toString("utf8");
    return {
      row,
      said,
      ms: { all: all.ms, exported: exported.ms },
      zip: { all: all.bytes.length, exported: exported.bytes.length },
      drives: Object.fromEntries(DRIVES.map((d) => [d, held(a[d], x[d])])),
      // the lists ticked whose file is not there
      without: row.lists.filter((l) => !entries.some((e) => LISTS[l].test(e.name))),
      // what the README names as left out of the drives
      left: [...(readme ?? "").matchAll(/^ {2}([CEZ]:\/.*): /gm)].map((m) => m[1]),
      readme: readme?.split("\r\n").filter((l) => l.includes(TOP) || l.includes("passwords")),
    };
  };
  const total = ({ drives }) =>
    DRIVES.reduce(
      (n, d) => ({ files: n.files + drives[d].exported.files, bytes: n.bytes + drives[d].exported.bytes }),
      {
        files: 0,
        bytes: 0,
      },
    );
  const rowSays = ({ row }) => Number(/(\d+) · /.exec(row.words)?.[1]);

  const seen = {};
  try {
    const made = await h.importDie(p);
    await powerOn(p, 1);
    await ran(MADE_MS);
    await stop(p);
    const card = (await state(p)).phones.find((x) => x.key === made.key);
    const window = () =>
      phoneMenu(p, card.name, "Phone content…", { done: `!!document.querySelector("[data-files-dialog]")` });
    await window();
    await has('[data-files-read="ready"]', 180_000, "the stopped phone's files");
    await p.setFiles("ngfxe_add", files);
    await has("[data-card-put]", 60_000, "the files on the card");
    await sleep(1000);
    seen.stopped = await both("stopped", async () => {
      await escape("[data-files-dialog]");
      await phoneMenu(p, card.name, "Export all content…", {
        done: `!!document.querySelector("[data-export-dialog]")`,
      });
    });

    await powerOn(p, 1, card.name);
    await ran(AGAIN_MS);
    await menuSection(p, "files");
    seen.running = await both("running", async () => {
      await click(p, "[data-files-back]", "");
      await click(p, "[data-files-head] [data-export-files]", "");
    });
    const [s, r] = [seen.stopped, seen.running];
    const named = new Set(r.left.map((n) => n.replace(":/", "/")));
    const alike = (d) => d.missing.length + d.more.length + d.other.length === 0 && d.same === d.all.files;
    const checks = {
      the_last_row_ticked: [s, r].every(
        ({ row }) =>
          row.kind === "file_system" && row.ticked === "true" && row.words.startsWith(`${TOP} (C:, E: and Z:)`),
      ),
      the_note_says_passwords: [s, r].every(({ row }) => row.note.includes("saved passwords")),
      three_folders: [s, r].every((x) => DRIVES.every((d) => x.drives[d].exported.files > 0)),
      stopped_the_files_of_save_all: DRIVES.every((d) => alike(s.drives[d])) && s.left.length === 0,
      stopped_as_many_as_the_row_says: total(s).files === rowSays(s),
      running_the_card_and_the_rom_alike: alike(r.drives.E) && alike(r.drives.Z),
      // the phone may make and delete files between the two saves; what the export left out it names
      running_the_phone_s_own_there_or_named: r.drives.C.missing.filter((n) => !named.has(`C/${n}`)).length <= 5,
      running_as_many_as_the_row_says: Math.abs(total(r).files + r.left.length - rowSays(r)) <= 5,
      the_lists_ticked_are_there: [s, r].every((x) => x.row.lists.length > 0 && x.without.length === 0),
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, seen, errors };
  } catch (e) {
    await shot("failed").catch(() => null);
    return { ok: false, why: String(e?.message ?? e).slice(0, 4000), seen, errors };
  } finally {
    dl.remove();
    await b.close();
  }
}
