// SPDX-License-Identifier: MPL-2.0
// The shot matrix's states of a phone's memory card (`./matrix.mjs`), on the demo core's slot (`card=…`,
// `src/core/mockFiles.ts`'s `CARD_DEMOS`): a new phone instance's Memory card row (with the dialog's line saying all is
// as by default), the files and the card's image picked for it, and files no card holds (the phone made all the same);
// the row of a phone that has a card, an empty slot or none, and *Memory card…* with a card taken out; the question of
// *Reset to factory state…* with a card in, and Start's about a phone an older ngfxe kept; *All files* with
// the card beside the phone memory's folders and how full it is (a card with a song and a clip, an empty one, a full one
// of 128 MB), and a kind's files on it; files put on a running phone's card: the question, the wait while it is off,
// what was done, and too much for the card; a card's file deleted (the question, and gone); the phone instance's export
// with its card; a phone whose files go on its card alone (`cardonly=1`): what it lists, files added from its kinds (the
// question, the wait until it has written, the wait while it is off, where an app is installed), none where no card is in,
// one that goes on writing, an app that is better installed over Bluetooth (`cardapps=1`), its own files with no
// Delete…, a memory that can't be read beside a card that can, its drives with the system's files, and its contacts,
// texts and calls, whole, with some lost and not to be read, and what an export says of them; and one that shows its
// drives over a link while it runs (`drives=1`): its own folders and its card's, one made and one to be deleted.

import { mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";

/** The configuration's *SIM and power* section, where the card's row is. */
const SIM = '[data-config-section="sim"]';
const KINDS = '[data-files="kinds"] [data-files-kind="all"]';
const READ = '[data-files-read="ready"]';

/** The files a state gives: a song of 1.2 MB and a tone of 0.3 MB; a clip of 40 MB, more than a 32 MB card has room
 *  for; a film of 140 MB, more than any card the apps make; a card's image. Made when a state first needs them. */
let made = null;
function given() {
  if (made === null) {
    const dir = join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-matrix-card");
    mkdirSync(dir, { recursive: true });
    made = {
      song: join(dir, "Summer.mp3"),
      tone: join(dir, "Tone.mp3"),
      film: join(dir, "Film.3gp"),
      huge: join(dir, "Holiday.3gp"),
      image: join(dir, "Card.img"),
      game: join(dir, "Game.jar"),
    };
    writeFileSync(made.song, Buffer.alloc(1_200_000, 7));
    writeFileSync(made.tone, Buffer.alloc(300_000, 5));
    writeFileSync(made.film, Buffer.alloc(40_000_000, 3));
    writeFileSync(made.huge, Buffer.alloc(140_000_000, 1));
    writeFileSync(made.image, Buffer.alloc(1_048_576, 0));
    writeFileSync(made.game, Buffer.alloc(62_000, 9));
  }
  return made;
}

/** The file input `#id`'s files set to `files` (paths), as a person's picker gives them. */
async function setFiles(page, id, files) {
  await setFilesAt(page, `#${id}`, files);
}

/** The first file input of `selector` given `files` (paths), as a person's picker gives them. */
async function setFilesAt(page, selector, files) {
  const { root } = await page.send("DOM.getDocument", { depth: -1, pierce: true });
  const { nodeId } = await page.send("DOM.querySelector", { nodeId: root.nodeId, selector });
  if (!nodeId) throw new Error(`no ${selector} on the page`);
  await page.send("DOM.setFileInputFiles", { nodeId, files });
}

/** The new phone's dialog of the demo's model with a slot (`card=none`: none in it yet), from its model's page. */
async function newPhone(d) {
  await d.go({ card: "none" });
  await d.wait('button[data-product="AB-12"]');
  await d.press('button[data-product="AB-12"]');
  await d.wait('li[data-ready="here"] button[data-start-new]');
  await d.press('li[data-ready="here"] button[data-start-new]');
  await d.wait("[data-new-phone]");
}

/** The new phone's dialog framed as a person reads its card row: the configuration's head (*Already the defaults* where
 *  nothing was changed, and *Reset to defaults*) and the row under it in sight, with nothing cut at the top of what
 *  scrolls: from its top where the row is in sight there, else the head at its top. */
async function framed(d) {
  const shown = await d.ctx.page.eval(`(() => {
    const head = document.querySelector("[data-new-phone] [data-settings] > div");
    const row = document.querySelector("[data-new-phone] [data-card-row]");
    if (!head || !row) return null;
    let pane = row.parentElement;
    while (pane && pane.scrollHeight <= pane.clientHeight) pane = pane.parentElement;
    const p = () => (pane ?? document.documentElement).getBoundingClientRect();
    if (pane) pane.scrollTop = 0;
    if (row.getBoundingClientRect().bottom > p().bottom + 1) head.scrollIntoView({ block: "start" });
    const [h, r] = [head.getBoundingClientRect(), row.getBoundingClientRect()];
    return h.top >= p().top - 1 && r.bottom <= p().bottom + 1;
  })()`);
  await sleep(200);
  if (shown !== true) d.lost("the new phone's card row and the configuration's head not both in sight");
}

/** The running phone's *Memory card › Music files*, its files read. */
async function cardMusic(d, section) {
  await allFiles(d, section);
  await d.press('li[data-folder="Memory card"] [data-row]');
  await d.wait('li[data-folder="Music files"]', 5000);
  await d.press('li[data-folder="Music files"] [data-row]');
  await d.wait(READ, 5000);
  await sleep(300);
}

/** `SIM and power` open alone among the configuration's sections, its card row in view: the section from its head at
 *  the top of what scrolls where the row is in sight so (nothing cut under the tabs or the heads above it), else the
 *  row in the middle. */
async function simOpen(d, within = "") {
  const ids = await d.ctx.page.eval(
    `[...document.querySelectorAll(${JSON.stringify(`${within}[data-config-section]`)})].map((s) => s.getAttribute("data-config-section"))`,
  );
  for (const id of ids) {
    const open = (await d.has(`${within}[data-config-section="${id}"][data-open]`)) === true;
    if (open !== (id === "sim")) {
      await d.press(`${within}[data-config-section="${id}"] h3 button`);
      await sleep(150);
    }
  }
  await sleep(250);
  await d.ctx.page.eval(`(() => {
    const section = document.querySelector(${JSON.stringify(`${within}${SIM}`)});
    if (!section) return true;
    const row = section.querySelector("[data-card-row]") ?? section;
    let pane = section.parentElement;
    while (pane && pane.scrollHeight <= pane.clientHeight) pane = pane.parentElement;
    section.scrollIntoView({ block: "start" });
    const p = (pane ?? document.documentElement).getBoundingClientRect();
    const r = row.getBoundingClientRect();
    if (r.bottom > p.bottom + 1 || r.top < p.top - 1) row.scrollIntoView({ block: "center" });
    return true;
  })()`);
  await sleep(150);
}

/** The phone's Configuration, its *SIM and power* open. */
async function configSim(d, section) {
  await section(d, "config");
  await simOpen(d, '[data-section-body="config"] ');
}

/** *All files* of the running phone's own files. */
async function allFiles(d, section) {
  await section(d, "files");
  // back up to the kinds from a folder or a kind shown
  for (let i = 0; i < 4 && !(await d.has(KINDS)) && (await d.has("[data-files-back]")); i++) {
    await d.press("[data-files-back]");
    await sleep(300);
  }
  await d.wait(KINDS, 10000);
  await d.wait(READ, 10000);
  await d.press('[data-files-kind="all"]');
  await d.wait(READ, 5000);
  await sleep(300);
}

/** The screens, given the matrix's own ways to a running phone (`start`) and to a section of its menu (`section`). */
export function cardScreens({ start, section }) {
  return {
    // a new phone instance of a model with a slot: its card row, an empty card of 32 MB by default, under the line
    // saying all is as by default
    async "card-new-phone"(d) {
      await newPhone(d);
      await d.state("card-new-phone", async () => {
        await simOpen(d, "[data-new-phone] ");
        if (!(await d.has("[data-new-phone] [data-card-row]"))) d.lost("no Memory card row in the new phone's dialog");
        await framed(d);
        await d.shot("card-new-phone");
      });
    },

    // what the person picked for the new phone's card: files (how many, how large), a card's image (its name); then
    // files more than any card holds: the phone made and started all the same, the card's failure said
    async "card-new-picked"(d) {
      const files = `[data-new-phone] input[aria-label="Files for the new phone's card"]`;
      await newPhone(d);
      await d.state("card-new-files", async () => {
        await simOpen(d, "[data-new-phone] ");
        await setFilesAt(d.ctx.page, files, [given().song, given().tone]);
        await d.wait("[data-new-phone] [data-card-files]", 5000);
        await framed(d);
        await d.shot("card-new-files");
      });
      await d.state("card-new-image", async () => {
        await setFilesAt(d.ctx.page, `[data-new-phone] input[aria-label="A card's image for the new phone"]`, [
          given().image,
        ]);
        await until(
          () =>
            d.ctx.page.eval(
              `document.querySelector("[data-new-phone] [data-card-files]")?.textContent === "Card.img" || null`,
            ),
          5000,
          "the image's name",
        );
        await framed(d);
        await d.shot("card-new-image");
      });
      await d.state("card-new-failed", async () => {
        await setFilesAt(d.ctx.page, files, [given().huge]);
        await until(
          () =>
            d.ctx.page.eval(
              `/^1 file /.test(document.querySelector("[data-new-phone] [data-card-files]")?.textContent ?? "") || null`,
            ),
          5000,
          "the film picked",
        );
        await d.press("[data-new-phone] button[type=submit]", "Start");
        await d.wait("[data-phone-keys]", 60000);
        await until(
          () => d.ctx.page.eval(`/The memory card was not put\\sin/.test(document.body.innerText) || null`),
          30000,
          "the card's failure, said",
        );
        await sleep(300);
        await d.shot("card-new-failed");
      });
    },

    // the row of a phone that has a card, then Memory card… from it; an empty slot; no slot; a card taken out
    async "card-config"(d) {
      await d.go({ card: "songs" });
      await start(d);
      await d.state("card-config-in", async () => {
        await configSim(d, section);
        if (!(await d.has(`${SIM} [data-card-row]`))) d.lost("no Memory card row in the phone's Configuration");
        await d.shot("card-config-in");
      });
      await d.state("card-dialog", async () => {
        await configSim(d, section);
        await d.press(`${SIM} [data-card-row] button`);
        await d.wait("[data-memory-card]", 5000);
        await sleep(300);
        await d.shot("card-dialog");
        await d.escape();
      });
      await d.go({ card: "none" });
      await start(d);
      await d.state("card-config-empty", async () => {
        await configSim(d, section);
        if (!(await d.has(`${SIM} [data-card-row="none"]`))) d.lost("no row of an empty slot");
        await d.shot("card-config-empty");
      });
      await d.go({ card: "out" });
      await start(d);
      await d.state("card-dialog-out", async () => {
        await configSim(d, section);
        await d.press(`${SIM} [data-card-row] button`);
        await d.wait("[data-memory-card]", 5000);
        await sleep(300);
        await d.shot("card-dialog-out");
        await d.escape();
      });
      await d.go();
      await start(d);
      await d.state("card-config-noslot", async () => {
        await configSim(d, section);
        if (await d.has("[data-card-row]")) d.lost("a Memory card row on a phone without a slot");
        await d.shot("card-config-noslot");
      });
    },

    // Reset to factory state… of a phone with a card in: what is lost, and that the card stays
    async "card-reset"(d) {
      await d.go({ card: "songs" });
      await d.wait('button[data-product="AB-12"]');
      await d.state("card-reset", async () => {
        await d.press('button[aria-label="Actions for Everyday phone"]');
        await d.press('[role="menuitem"]', "Reset to factory state");
        await d.wait('[role="alertdialog"]', 5000);
        await d.shot("card-reset");
        await d.escape();
      });
    },

    // Start of a phone an older ngfxe kept, a card in it: keep it or reset it, and what a reset loses
    async "card-kept"(d) {
      await d.go({ card: "songs", kept: "older" });
      await d.wait('button[data-product="AB-12"]');
      await d.state("card-kept", async () => {
        await d.press('button[aria-label="Start Everyday phone"]');
        await d.wait('[role="alertdialog"]', 5000);
        await d.shot("card-kept");
        await d.escape();
      });
    },

    // All files: the card beside the phone memory's folders, how full it is, the phone memory's room; a kind's files
    // on the card; an empty card; a full one of 128 MB
    async "card-files"(d) {
      await d.go({ card: "songs", queue: "1" });
      await start(d);
      await d.state("card-files-all", async () => {
        await allFiles(d, section);
        if (!(await d.has('li[data-folder="Memory card"]'))) d.lost("no Memory card folder in All files");
        await d.ctx.page.eval(
          `document.querySelector('li[data-folder="Memory card"]')?.scrollIntoView({ block: "center" }) ?? true`,
        );
        await sleep(200);
        await d.shot("card-files-all");
      });
      await d.state("card-files-marked", async () => {
        await section(d, "files");
        if (await d.has("[data-files-back]")) await d.press("[data-files-back]");
        await d.wait(KINDS, 10000);
        await d.press('[data-files-kind="music"]');
        await d.wait(READ, 5000);
        await sleep(300);
        await d.shot("card-files-marked");
      });
      for (const [card, name] of [
        ["empty", "card-files-empty"],
        ["full", "card-files-full"],
      ]) {
        await d.go({ card, queue: "1" });
        await start(d);
        await d.state(name, async () => {
          await allFiles(d, section);
          await d.ctx.page.eval(
            `document.querySelector('li[data-folder="Memory card"]')?.scrollIntoView({ block: "center" }) ?? true`,
          );
          await sleep(200);
          await d.shot(name);
        });
      }
    },

    // files put on a running phone's card: the question, the wait while it is off (a change of the card taking 8 s),
    // what was done, and a clip too big for the card
    async "card-add"(d) {
      await d.go({ card: "songs", queue: "1", cardwait: "8000" });
      await start(d);
      const music = () => cardMusic(d, section);
      await d.state("card-add-ask", async () => {
        await music();
        await setFiles(d.ctx.page, "ngfxe_add", [given().song]);
        await d.wait("[data-card-add-ask]", 5000);
        await sleep(300);
        await d.shot("card-add-ask");
      });
      await d.state("card-add-wait", async () => {
        await d.press("[data-card-add-go]");
        await sleep(1500);
        await d.shot("card-add-wait");
      });
      await d.state("card-add-done", async () => {
        // the phone running again, the song on the card
        await until(() => d.has("[data-phone-keys]"), 30000, "the phone running again");
        await until(() => d.has('li[data-file][aria-label="Summer.mp3"]'), 30000, "the song on the card");
        // what was done, said
        await until(
          () => d.ctx.page.eval(`document.body.innerText.includes("Summer.mp3 is on the memory card") || null`),
          10000,
          "what was done, said",
        );
        await sleep(300);
        await d.shot("card-add-done");
      });
      await d.state("card-add-refused", async () => {
        await music();
        await setFiles(d.ctx.page, "ngfxe_add", [given().film]);
        await d.wait("[data-card-add-ask]", 5000);
        await d.press("[data-card-add-go]");
        await until(
          // each number with its unit on one line: a no-break space between them
          () => d.ctx.page.eval(`/the files need 40\\.1\\sMB/.test(document.body.innerText) || null`),
          30000,
          "the refusal",
        );
        await sleep(300);
        await d.shot("card-add-refused");
      });
    },

    // a song deleted from the running phone's card, over its cable: the question, and the song gone
    async "card-delete"(d) {
      await d.go({ card: "songs", queue: "1" });
      await start(d);
      await d.state("card-delete-ask", async () => {
        await cardMusic(d, section);
        await d.press('li[data-file][aria-label="Song.mp3"] button[aria-label="Delete…: Song.mp3"]');
        await d.wait("[data-delete-ask]", 5000);
        await sleep(400);
        await d.shot("card-delete-ask");
      });
      await d.state("card-delete-done", async () => {
        await d.press("[data-delete-ask] button", "Delete");
        await until(
          () => d.ctx.page.eval(`!document.querySelector('li[data-file][aria-label="Song.mp3"]') || null`),
          30000,
          "the song gone",
        );
        await sleep(300);
        await d.shot("card-delete-done");
      });
    },

    // the card's folders: a new one's name asked, one that is taken, the new one there; and one to be deleted with all in it
    async "card-folders"(d) {
      const type = async (text) => {
        await d.ctx.page.eval(`document.querySelector("[data-new-folder-name]").select()`);
        await d.type(text);
      };
      await d.go({ card: "songs", cardonly: "1" });
      await start(d);
      const card = async () => {
        await allFiles(d, section);
        await d.press('li[data-folder="Memory card (E:)"] button');
        await d.wait("[data-new-folder]", 10000);
      };
      await d.state("card-folder-new", async () => {
        await card();
        await d.press("[data-new-folder]");
        await d.wait("[data-new-folder-go]", 5000);
        await type("Holiday 2004");
        await d.shot("card-folder-new");
      });
      await d.state("card-folder-taken", async () => {
        await type("sounds");
        await d.shot("card-folder-taken");
      });
      await d.state("card-folder-made", async () => {
        await type("Holiday 2004");
        await d.press("[data-new-folder-go]");
        await d.wait('li[data-folder="Holiday 2004"]', 30000);
        await sleep(400);
        await d.shot("card-folder-made");
      });
      await d.state("card-folder-delete", async () => {
        await d.press('li[data-folder="Sounds"] [data-delete-folder]');
        await d.wait("[data-delete-folder-ask]", 5000);
        await sleep(400);
        await d.shot("card-folder-delete");
      });
    },

    // a phone that shows its drives over a link while it runs: the folder with all that is a person's in its memory, a folder
    // to be made in it, being made and there, one to be deleted with all in it, and one of its card, the phone on throughout
    async "card-reached"(d) {
      await d.go({ card: "songs", cardonly: "1", drives: "1", cardwait: "6000" });
      await start(d);
      const at = async (...names) => {
        await allFiles(d, section);
        for (const name of names) {
          await d.press(`li[data-folder="${name}"] button`);
          await d.wait("[data-new-folder]", 10000).catch(() => undefined);
          await sleep(200);
        }
      };
      await d.state("card-reached-c", async () => {
        await at("Phone memory (C:)", "Nokia");
        await d.shot("card-reached-c");
      });
      await d.state("card-reached-new", async () => {
        await d.press('li[data-folder="Images"] button');
        await d.wait('li[data-file], [data-files="folder"] li', 10000);
        await d.press("[data-new-folder]");
        await d.wait("[data-new-folder-go]", 5000);
        await d.type("Holiday 2004");
        await d.shot("card-reached-new");
      });
      await d.state("card-reached-making", async () => {
        await d.press("[data-new-folder-go]");
        await d.wait("[data-card-doing]", 5000);
        await sleep(400);
        await d.shot("card-reached-making");
      });
      await d.state("card-reached-made", async () => {
        await d.wait('li[data-folder="Holiday 2004"]', 30000);
        await sleep(400);
        await d.shot("card-reached-made");
      });
      await d.state("card-reached-delete", async () => {
        await at("Phone memory (C:)", "Nokia", "Sounds");
        await d.press('li[data-folder="Digital"] [data-delete-folder]');
        await d.wait("[data-delete-folder-ask]", 5000);
        await sleep(400);
        await d.shot("card-reached-delete");
        await d.escape();
      });
      await d.state("card-reached-e", async () => {
        await at("Memory card (E:)");
        await d.shot("card-reached-e");
      });
    },

    // a phone whose Gallery a cable reaches: the folders in it, those it came with to stay; one made there, and one of a
    // person's to be deleted
    async "gallery-folders"(d) {
      await d.go({});
      await start(d);
      await d.state("gallery-folders", async () => {
        await allFiles(d, section);
        await d.press('li[data-folder="Gallery"] button');
        await d.wait('li[data-folder="Music"] [data-delete-folder]', 10000);
        await sleep(200);
        await d.shot("gallery-folders");
      });
      await d.state("gallery-folder-made", async () => {
        await d.press('li[data-folder="Graphics"] button');
        await d.wait("[data-new-folder]", 10000);
        await d.press("[data-new-folder]");
        await d.wait("[data-new-folder-go]", 5000);
        await d.type("Holiday 2004");
        await d.press("[data-new-folder-go]");
        await d.wait('li[data-folder="Holiday 2004"]', 30000);
        await sleep(400);
        await d.shot("gallery-folder-made");
      });
      await d.state("gallery-folder-delete", async () => {
        await d.press('li[data-folder="Holiday 2004"] [data-delete-folder]');
        await d.wait("[data-delete-folder-ask]", 5000);
        await sleep(400);
        await d.shot("gallery-folder-delete");
      });
    },

    // a phone whose files go on its card alone: what it lists, with no lists it can't read; its own files with no Delete…,
    // and why; its Actions; its card's file to be deleted; a game added from the kinds, the question, the wait while the
    // phone is off, and where the game is installed
    async "card-only"(d) {
      await d.go({ card: "songs", cardonly: "1", cardwait: "8000" });
      await start(d);
      const kinds = async () => {
        await section(d, "files");
        if (await d.has("[data-files-back]")) await d.press("[data-files-back]");
        await d.wait(KINDS, 10000);
        await d.wait(READ, 10000);
        await sleep(300);
      };
      await d.state("card-only-kinds", async () => {
        await kinds();
        if (!(await d.has("[data-files-head] [data-add-files]"))) d.lost("no Add files… at the kinds");
        await d.shot("card-only-kinds");
      });
      await d.state("card-only-kept", async () => {
        await kinds();
        await d.press('[data-files-kind="pictures"]');
        await d.wait("[data-deleted-on-phone]", 5000);
        await sleep(300);
        await d.shot("card-only-kept");
      });
      await d.state("card-only-all", async () => {
        await allFiles(d, section);
        await d.shot("card-only-all");
      });
      await d.state("card-only-actions", async () => {
        await section(d, "actions");
        await d.ctx.page.eval(
          `document.querySelector("[data-section-body='actions'] [data-add-files]")?.scrollIntoView({ block: "center" }) ?? true`,
        );
        await sleep(200);
        await d.shot("card-only-actions");
      });
      await d.state("card-only-delete", async () => {
        await kinds();
        await d.press('[data-files-kind="music"]');
        await d.wait('li[data-file][aria-label="Song.mp3"]', 5000);
        await d.press('li[data-file][aria-label="Song.mp3"] button[aria-label="Delete…: Song.mp3"]');
        await d.wait("[data-delete-ask]", 5000);
        await sleep(400);
        await d.shot("card-only-delete");
        await d.escape();
      });
      await d.state("card-only-ask", async () => {
        await kinds();
        await setFiles(d.ctx.page, "ngfxe_add", [given().game]);
        await d.wait("[data-card-add-ask]", 5000);
        await sleep(300);
        await d.shot("card-only-ask");
      });
      await d.state("card-only-off", async () => {
        await d.press("[data-card-add-go]");
        await d.wait("[data-card-doing]", 5000);
        await sleep(1000);
        await d.shot("card-only-off");
      });
      await d.state("card-only-done", async () => {
        await d.wait("[data-card-put]", 30000);
        await until(() => d.has("[data-phone-keys]"), 30000, "the phone running again");
        await d.wait(READ, 10000);
        await sleep(300);
        await d.shot("card-only-done");
      });
    },

    // a phone whose apps are better installed over Bluetooth than from its card: that, under the game added
    async "card-apps"(d) {
      await d.go({ card: "songs", cardonly: "1", cardapps: "1", queue: "1" });
      await start(d);
      await d.state("card-apps-done", async () => {
        await section(d, "files");
        await d.wait(KINDS, 10000);
        await d.wait(READ, 10000);
        await setFiles(d.ctx.page, "ngfxe_add", [given().game]);
        await d.wait("[data-card-add-ask]", 5000);
        await d.press("[data-card-add-go]");
        await d.wait("[data-card-put]", 30000);
        await until(() => d.has("[data-phone-keys]"), 30000, "the phone running again");
        await d.wait(READ, 10000);
        await sleep(300);
        await d.shot("card-apps-done");
      });
    },

    // no card in the phone: said before any file is asked for; a phone that is writing: waited for, then left on
    async "card-only-not"(d) {
      const add = async () => {
        await section(d, "files");
        await d.wait(KINDS, 10000);
        await d.wait(READ, 10000);
      };
      await d.go({ card: "none", cardonly: "1" });
      await start(d);
      await d.state("card-only-none", async () => {
        await add();
        await d.press("[data-files-head] [data-add-files]");
        await d.wait("[data-card-none-ask]", 5000);
        await sleep(300);
        await d.shot("card-only-none");
      });
      await d.go({ card: "songs", cardonly: "1", phonefiles: "writing", cardwait: "8000" });
      await start(d);
      await d.state("card-only-writing", async () => {
        await add();
        await setFiles(d.ctx.page, "ngfxe_add", [given().game]);
        await d.wait("[data-card-add-ask]", 5000);
        await d.press("[data-card-add-go]");
        await d.wait("[data-card-doing]", 5000);
        await sleep(1000);
        await d.shot("card-only-writing");
      });
      await d.state("card-only-writes-on", async () => {
        await until(
          () => d.ctx.page.eval(`document.body.innerText.includes("The phone is still writing to its memory") || null`),
          20000,
          "why it was left on",
        );
        await sleep(300);
        await d.shot("card-only-writes-on");
      });
      await d.go({ card: "songs", cardonly: "1", phonefiles: "unread" });
      await start(d);
      await d.state("card-only-alone", async () => {
        await add();
        await d.wait("[data-files-failed]", 5000);
        await sleep(300);
        await d.shot("card-only-alone");
      });
    },

    // the drives of a phone that has them: a system folder of its own memory, the card's top, the top of the built-in files, a
    // folder of hundreds and its end, none built in with the pre-built content left out, a search through them all, and what
    // is there before their lists are
    async "card-only-drives"(d) {
      await d.go({ card: "songs", cardonly: "1" });
      await start(d);
      const at = async (...names) => {
        await allFiles(d, section);
        for (const name of names) {
          await d.press(`li[data-folder="${name}"] button`);
          await d.wait('[data-files="folder"] li', 10000);
          await sleep(200);
        }
      };
      for (const [state, names] of [
        ["card-only-c", ["Phone memory (C:)", "System", "Data"]],
        ["card-only-e", ["Memory card (E:)"]],
        ["card-only-z", ["Built-in files (Z:)"]],
        ["card-only-libs", ["Built-in files (Z:)", "System", "Libs"]],
      ])
        await d.state(state, async () => {
          await at(...names);
          await d.shot(state);
        });
      await d.state("card-only-libs-end", async () => {
        await d.ctx.page.eval(
          `document.querySelector("[data-files-more]")?.scrollIntoView({ block: "center" }) ?? true`,
        );
        await sleep(300);
        await d.shot("card-only-libs-end");
      });
      await d.state("card-only-own", async () => {
        await at();
        await d.press("[data-view-menu]");
        await d.wait("[data-show-prebuilt]", 5000);
        await sleep(300);
        await d.press("[data-show-prebuilt]");
        await sleep(400);
        await d.shot("card-only-own");
        await d.press("[data-view-menu]");
        await d.wait("[data-show-prebuilt]", 5000);
        await sleep(300);
        await d.press("[data-show-prebuilt]");
      });
      await d.state("card-only-found", async () => {
        await at();
        await d.ctx.page.eval(`document.querySelector("[data-list-tools] input").focus()`);
        await d.ctx.page.send("Input.insertText", { text: "cal" });
        await sleep(400);
        await d.shot("card-only-found");
      });
      // the drives are there before their lists are
      await d.go({ card: "songs", cardonly: "1", phonefiles: "lists" });
      await start(d);
      await d.state("card-only-lists", async () => {
        await allFiles(d, section);
        await d.shot("card-only-lists");
      });
      await d.state("card-only-lists-z", async () => {
        await d.press('li[data-folder="Built-in files (Z:)"] button');
        await sleep(500);
        await d.shot("card-only-lists-z");
      });
    },

    // the contacts, the texts and the calls such a phone keeps in its files: the lists, a contact's own card, some of them
    // lost, none to be read, and the export of all content that has them
    async "card-only-lists"(d) {
      const lists = async (personal) => {
        await d.go({ card: "songs", cardonly: "1", ...(personal === undefined ? {} : { personal }) });
        await start(d);
        await section(d, "files");
        await d.wait(KINDS, 10000);
        await d.wait(READ, 10000);
      };
      const list = async (id) => {
        await d.press(`[data-files-kind="${id}"]`);
        await d.wait("[data-personal]", 5000);
        await sleep(300);
      };
      await lists();
      await d.state("card-only-contacts", async () => {
        await list("contacts");
        await d.shot("card-only-contacts");
      });
      await d.state("card-only-contact", async () => {
        await d.press('[data-contact="1"] button');
        await d.wait("[data-contact-card]", 5000);
        await sleep(300);
        await d.shot("card-only-contact");
        await d.escape();
        await d.press("[data-files-back]");
        await sleep(300);
      });
      await d.state("card-only-talks", async () => {
        await list("messages");
        await d.shot("card-only-talks");
      });
      await d.state("card-only-talk", async () => {
        await d.press('[data-talk="15550101"] button');
        await d.wait("[data-talk-view]", 5000);
        await sleep(600);
        await d.shot("card-only-talk");
        await d.press("[data-files-back]");
        await sleep(300);
        await d.press("[data-files-back]");
        await sleep(300);
      });
      await d.state("card-only-calendar", async () => {
        await list("calendar");
        await d.shot("card-only-calendar");
        await d.press("[data-files-back]");
        await sleep(300);
      });
      await d.state("card-only-calls", async () => {
        await list("calls");
        await d.shot("card-only-calls");
        await d.press("[data-files-back]");
        await sleep(300);
      });
      await d.state("card-only-export", async () => {
        await d.press("[data-export-files]");
        await d.wait('[data-export-dialog][aria-busy="false"]', 10000);
        await sleep(300);
        await d.shot("card-only-export");
        await d.escape();
      });
      await lists("short");
      await d.state("card-only-lost", async () => {
        await list("contacts");
        await d.shot("card-only-lost");
      });
      await lists("failed");
      await d.state("card-only-unread", async () => {
        await list("contacts");
        await d.shot("card-only-unread");
      });
    },

    // the running phone exported with its card: *Export phone instance…* from its Actions
    async "card-export"(d) {
      await d.go({ card: "songs", queue: "1" });
      await start(d);
      await d.state("card-export", async () => {
        await section(d, "actions");
        await d.press('[data-section-body="actions"] button', "Export phone instance");
        await d.wait("[data-export-instance]", 5000);
        await sleep(400);
        await d.shot("card-export");
        await d.escape();
      });
    },
  };
}
