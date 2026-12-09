// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `phone-files` scene: a real phone's own files in the page. Beside the running phone, the section lists its
// kinds with their counts; a picture's thumbnail and its preview are drawn from its own bytes; a file saved alone is the
// same bytes as in *Export all content*, which holds every file the list counted, and a README with no path of this
// computer's. A text sent to the phone through its network is in its messages, read over its cable as they are opened; its
// conversation is saved as a page to read, and is in the export. Its Java apps are listed by their names and icons, and one is
// deleted with all its files, on a phone that takes them off over the cable. A picture added from the first screen is among the
// pictures once the phone has it, one added in a folder of its Gallery is there, and each is gone once it was deleted.
// Stopped, the phone's files are read again from what was kept, in a window over Home, and are as many.
// The page, the die's phone and the downloads are the harness's (`h`: e2e.mjs's `page`, `importDie`, `downloads`);
// `shots`: a folder for what the page showed (emulator output: outside the repository).
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { click, clickSettled, menuSection, phoneMenu, powerOn, state, stop, untilMachine } from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

const sha = (b) => createHash("sha256").update(b).digest("hex");

/** What the kinds' list shows: whether it is read, when (*Refresh* says it), and each kind's count. */
const LISTED = `(() => {
  const read = document.querySelector("[data-files-read]");
  if (read?.dataset.filesRead !== "ready") return null;
  const kinds = {};
  for (const r of document.querySelectorAll("[data-files-kind]")) {
    const n = /(\\d+) · /.exec(r.textContent);
    kinds[r.dataset.filesKind] = n ? Number(n[1]) : 0;
  }
  const said = document.querySelector("[data-refresh]")?.getAttribute("aria-description") ?? "";
  return Object.keys(kinds).length > 0 ? { said, kinds } : null;
})()`;

/** The rows shown: each file's name, whether its thumbnail is drawn, and whether it came with the phone. */
const ROWS = `[...document.querySelectorAll("li[data-file]")].map((r) => ({
  name: r.getAttribute("aria-label"),
  words: r.textContent,
  picture: !!r.querySelector("[data-picture]"),
  prebuilt: !!r.querySelector('[data-mark="prebuilt"]'),
}))`;

/** The preview's picture: its size, and how many colours it has (one: nothing was drawn). */
const PICTURE = `(() => {
  const c = document.querySelector('[data-slot="preview"] canvas');
  if (!c || c.width === 0) return null;
  const px = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
  const seen = new Set();
  for (let i = 0; i < px.length; i += 4) seen.add((px[i] << 16) | (px[i + 1] << 8) | px[i + 2]);
  return { width: c.width, height: c.height, colours: seen.size };
})()`;

/** What the messages' list says: the conversations' words, or why there are none. */
const TALKS = `[...document.querySelectorAll("[data-personal] li[data-talk]")].map((r) => r.textContent)`;
/** How a read of personal data ended: that it did, or what the page says of one that gave nothing; null while a list waits
 *  or is being read. A section that is no longer open says nothing more. */
const READ = `document.querySelector("[data-personal]") === null ? "the list is not open" : document.querySelector("[data-list-reading]") !== null ? null : document.querySelector("[data-list-ended]")?.textContent ?? (document.querySelector("[data-list-read]") ? "read" : null)`;

const TEXT = "The boat leaves at noon.";

/** A text sent to the phone by its network, and read from it in the page: the conversation's words. */
async function textRead(p) {
  await menuSection(p, "actions");
  // the phone takes a text once it is on the network
  await untilMachine(
    p,
    async () =>
      (await p.eval(
        `[...document.querySelectorAll("[data-menu-scroll] button")].some((b) => b.textContent.startsWith("Incoming text message") && !b.disabled) || null`,
      )) && (await state(p)),
    "the phone on the network",
  );
  await clickSettled(p, "[data-menu-scroll] button", "Incoming text message");
  await clickSettled(p, 'textarea[name="text"]', "");
  await p.send("Input.insertText", { text: TEXT });
  await clickSettled(p, '[role="dialog"] button[type="submit"]', "Send");
  await menuSection(p, "files");
  // on a narrower window the section slides in: a click at a row on its way lands beside the sheet, and closes it
  await clickSettled(p, '[data-files-kind="messages"]', "");
  await until(() => p.eval(`document.querySelector("[data-personal]") !== null || null`), 10000, "the messages' list");
  return until(
    async () => {
      const how = await until(() => p.eval(READ), 240000, "the messages read");
      if (how !== "read") throw new Error(`the messages were not read: ${how}`);
      const talks = await p.eval(TALKS);
      const it = talks.find((t) => t.includes(TEXT));
      if (it) return it;
      // it had not come when they were read
      await sleep(5000);
      await click(p, '[data-files-head] button[aria-label="Refresh"]', "");
      await sleep(500);
      return null;
    },
    300000,
    "the text among the messages",
  );
}

/** A picture of 24 by 24 pixels: a Windows bitmap of 24 bits. */
function bmp() {
  const side = 24;
  const b = Buffer.alloc(54 + side * side * 3, 0x60);
  b.write("BM", 0, "latin1");
  for (const [at, v] of [
    [2, b.length],
    [6, 0],
    [10, 54],
    [14, 40],
    [18, side],
    [22, side],
    [26, 1 | (24 << 16)],
    [30, 0],
    [34, side * side * 3],
    [38, 0],
    [42, 0],
    [46, 0],
    [50, 0],
  ])
    b.writeUInt32LE(v, at);
  return b;
}

const rowOf = (name) => `li[data-file][aria-label="${name}"]`;
const shown = (p, sel, what, limit = 180000) =>
  until(() => p.eval(`document.querySelector('${sel}') !== null || null`), limit, what);
const gone = (p, sel, what) => until(() => p.eval(`document.querySelector('${sel}') === null || null`), 120000, what);

/** Two pictures added by the page, without a *Refresh*, and deleted: one from the first screen, to where the phone keeps
 *  pictures, and out again by its row's bin; one into a folder of the Gallery, and out again chosen. How long each took to
 *  show, ms; whether the install queue stood in sight; where the keyboard was after the first; whether one came back. */
async function addAndDelete(p, dir, shot) {
  const seen = {};
  const [one, two] = ["ngfxe-one.bmp", "ngfxe-two.bmp"];
  const files = [one, two].map((name) => join(dir, name));
  for (const f of files) writeFileSync(f, bmp());
  let t = Date.now();
  await p.setFiles("ngfxe_add", [files[0]]);
  await shown(p, "[data-install-panel]", "the install queue", 10000);
  await sleep(500);
  seen.queue = await p.eval(`(() => {
    const at = document.querySelector("[data-install-panel]");
    const r = at.getBoundingClientRect();
    return [0.1, 0.5, 0.9].every((x) => at.contains(document.elementFromPoint(r.x + r.width * x, r.y + r.height / 2)));
  })()`);
  await shot("added");
  await menuSection(p, "files");
  await clickSettled(p, '[data-files-kind="pictures"]', "");
  await shown(p, rowOf(one), "the first picture in Pictures");
  seen.added = Date.now() - t;
  // written whole: it can be deleted
  await shown(p, `${rowOf(one)} [data-delete-file]`, "its bin", 120000);
  await shot("in-pictures");
  const next = await p.eval(`document.querySelector('${rowOf(one)}').nextElementSibling?.getAttribute("aria-label")`);
  await clickSettled(p, `${rowOf(one)} [data-delete-file]`, "");
  await clickSettled(p, "[data-delete-ask] button", "Delete");
  await gone(p, rowOf(one), "the first picture deleted");
  seen.next = { row: next, focus: await p.eval(`document.activeElement.closest("li")?.getAttribute("aria-label")`) };
  await click(p, "[data-files-back]", "");

  await clickSettled(p, '[data-files-kind="all"]', "");
  await click(p, 'li[data-folder="Gallery"] [data-row]', "");
  await click(p, 'li[data-folder="Graphics"] [data-row]', "");
  t = Date.now();
  await p.setFiles("ngfxe_add", [files[1]]);
  await sleep(500);
  await menuSection(p, "files");
  await shown(p, rowOf(two), "the second picture in its folder");
  seen.put = Date.now() - t;
  await shot("in-a-folder");
  await until(
    async () => {
      await p.eval(`document.querySelector('${rowOf(two)} [data-slot="checkbox"][data-state="unchecked"]')?.click()`);
      return p.eval(`document.querySelector("[data-delete-chosen]") !== null || null`);
    },
    120000,
    "the second picture written whole",
  );
  await clickSettled(p, "[data-delete-chosen]", "");
  await clickSettled(p, "[data-delete-ask] button", "Delete");
  t = Date.now();
  await gone(p, rowOf(two), "the second picture deleted");
  seen.deleted = Date.now() - t;
  // and the phone's own listing, read again, has them no more
  await sleep(15000);
  seen.back = await p.eval(`document.querySelector('${rowOf(two)}') !== null`);
  for (let i = 0; i < 3; i++) await click(p, "[data-files-back]", "");
  await clickSettled(p, '[data-files-kind="pictures"]', "");
  seen.back ||= await p.eval(`document.querySelector('${rowOf(one)}') !== null`);
  await click(p, "[data-files-back]", "");
  return seen;
}

/** The apps as they are listed: their names, with an icon of their own or not, and one deleted with all its files where the
 *  phone can (null elsewhere): how many files there are fewer. */
async function appsAndDelete(p, shot) {
  const all = () => p.eval(LISTED).then((l) => l?.kinds ?? null);
  const before = await until(all, 30000, "the kinds");
  const seen = { counted: before.apps, deleted: null };
  if (before.apps === 0) return { ...seen, apps: [] };
  await clickSettled(p, '[data-files-kind="apps"]', "");
  await shown(p, "li[data-app] [data-picture]", "an app's icon", 30000);
  await sleep(1000);
  seen.apps = await p.eval(
    `[...document.querySelectorAll("li[data-app]")].map((x) => ({ name: x.getAttribute("aria-label"), icon: !!x.querySelector("[data-picture]") }))`,
  );
  await shot("apps");
  const name = await p.eval(
    `document.querySelector("[data-delete-file]")?.closest("li").getAttribute("aria-label") ?? null`,
  );
  if (name !== null) {
    await clickSettled(p, `${rowOf(name)} [data-delete-file]`, "");
    await clickSettled(p, "[data-delete-ask] button", "Delete");
    await gone(p, rowOf(name), "the app deleted");
    // and the phone's own listing, read again, has it no more
    await sleep(15000);
  }
  seen.back = name !== null && (await p.eval(`document.querySelector('${rowOf(name)}') !== null`));
  await click(p, "[data-files-back]", "");
  if (name !== null) seen.deleted = before.all - (await until(all, 30000, "the kinds again")).all;
  return seen;
}

export async function phoneFilesScene(h) {
  const { b, p, errors } = await h.page();
  const dl = await h.downloads(b);
  const shot = async (name) => {
    if (!h.shots) return;
    await sleep(500);
    mkdirSync(h.shots, { recursive: true });
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(h.shots, `${name}.png`), Buffer.from(data, "base64"));
  };
  /** The overlay `sel` closed by Escape, and gone. */
  const escape = async (sel) => {
    for (const type of ["keyDown", "keyUp"])
      await p.send("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await until(() => p.eval(`!document.querySelector(${JSON.stringify(sel)}) || null`), 5000, `${sel} closed`);
  };
  const seen = {};
  try {
    const made = await h.importDie(p);
    await powerOn(p, 1);
    await menuSection(p, "files");
    const running = await until(() => p.eval(LISTED), 120000, "the running phone's files");
    seen.running = running;
    await shot("running-kinds");

    // the kind with the most pictures: its rows, its thumbnails, a preview
    const kind = running.kinds.pictures >= running.kinds.photos ? "pictures" : "photos";
    await clickSettled(p, `[data-files-kind="${kind}"]`, "");
    const rows = await until(
      async () => {
        const r = await p.eval(ROWS);
        return r.length > 0 && r.some((x) => x.picture) ? r : null;
      },
      60000,
      "a thumbnail drawn",
    );
    seen.rows = { count: rows.length, prebuilt: rows.filter((r) => r.prebuilt).length };
    await shot("running-pictures");
    const of = rows.find((r) => r.picture);
    await click(p, `li[data-file][aria-label="${of.name}"] [data-row]`, "");
    seen.preview = await until(() => p.eval(PICTURE), 30000, "the preview's picture");
    await shot("running-preview");
    await click(p, "[data-save-shown]", "");
    // a first boot rewrites the blocks round the factory's files: a save waits until its file's are quiet
    const alone = await dl.wait("");
    const one = readFileSync(alone);
    await escape("[data-file-preview]");

    // a text, from the network to the phone, and over its cable into the page
    await click(p, "[data-files-back]", "");
    seen.text = await textRead(p);
    await shot("messages");
    await click(p, "li[data-talk] button", TEXT);
    await until(() => p.eval(`!!document.querySelector("[data-talk-view]") || null`), 5000, "the conversation");
    await shot("conversation");
    await click(p, "[data-save-personal]", "");
    const talk = zipEntries(readFileSync(await dl.wait(".zip"))).find((e) => e.name.endsWith("Conversations.html"));
    await click(p, "[data-files-back]", "");
    await click(p, "[data-files-back]", "");

    // the Java apps as apps, and one off the phone
    seen.apps = await appsAndDelete(p, shot);

    // everything, as one package: what is listed now (a phone in its first seconds may have listed fewer)
    const listed = await until(() => p.eval(LISTED), 30000, "the kinds again");
    seen.listed = listed.kinds.all;
    await click(p, "[data-files-head] [data-export-files]", "");
    await until(() => p.eval(`!!document.querySelector("[data-export-kind]") || null`), 30000, "what to export");
    await shot("export");
    await click(p, "[data-export-run]", "");
    const said = await until(
      () => p.eval(`document.querySelector("[data-export-done]")?.textContent ?? null`),
      120000,
      "the export's end",
    );
    await shot("export-done");
    const zip = readFileSync(await dl.wait(".zip"));
    const entries = zipEntries(zip);
    const readme = entries.find((e) => e.name === "README.txt");
    // the phone's own files; its personal data is beside them
    const files = entries.filter(
      (e) => /^(Gallery|Apps and games|Other files)\//.test(e.name) && !e.name.endsWith("/"),
    );
    const page = entries.find((e) => e.name === "Messages/Conversations.html");
    seen.export = {
      personal: entries.filter((e) => !files.includes(e)).map((e) => e.name),
      said,
      files: files.length,
      names: files.slice(0, 5).map((e) => e.name),
      readme: readme?.data.toString("utf8"),
    };
    const twin = files.find((e) => sha(e.data) === sha(one));
    await escape("[data-export-dialog]");

    // pictures onto the phone, and off it again
    seen.put = await addAndDelete(p, dirname(alone), shot);
    await shot("after-delete");

    // the same phone stopped: read from what was kept
    await stop(p);
    const card = (await state(p)).phones.find((x) => x.key === made.key);
    await phoneMenu(p, card.name, "Phone content…", { done: `!!document.querySelector("[data-files-dialog]")` });
    const stopped = await until(() => p.eval(LISTED), 120000, "the stopped phone's files");
    seen.stopped = stopped;
    await shot("stopped-kinds");
    const checks = {
      lists_files: running.kinds.all > 0 && running.kinds.all >= running.kinds.photos + running.kinds.pictures,
      says_when: /^Last read \d\d:\d\d:\d\d$/.test(running.said),
      prebuilt_told: seen.rows.prebuilt > 0,
      preview_drawn: seen.preview.colours > 1,
      saved_by_its_name: basename(alone) === of.name,
      same_bytes_in_the_export: twin !== undefined,
      export_is_everything: files.length === listed.kinds.all,
      readme_names_no_path: readme !== undefined && !/[A-Z]:\\|\/Users\/|\/home\//.test(readme.data.toString("utf8")),
      text_read_from_the_phone: seen.text.includes(TEXT),
      conversation_saved: talk?.data.toString("utf8").includes(TEXT) === true,
      text_in_the_export: page?.data.toString("utf8").includes(TEXT) === true,
      apps_by_name:
        seen.apps.apps.length === seen.apps.counted &&
        seen.apps.apps.every((a) => !a.icon || !/\.ja[rd]$/i.test(a.name)),
      app_deleted_whole: seen.apps.deleted === null || (seen.apps.deleted >= 2 && !seen.apps.back),
      added_and_deleted: !seen.put.back,
      install_queue_in_sight: seen.put.queue,
      the_next_row_after_a_delete: seen.put.next.row === seen.put.next.focus,
      stopped_as_many: stopped.kinds.all === listed.kinds.all,
      stopped_says_when: /^Last kept /.test(stopped.said),
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, seen, errors };
  } finally {
    dl.remove();
    await b.close();
  }
}
