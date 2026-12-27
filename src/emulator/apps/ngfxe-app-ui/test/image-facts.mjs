// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `image-facts` scene: a new phone is made with what its flash image is (its memory card's slot, the options
// its phone takes), however early it is asked for. A page switches to a family's module by starting another core, and
// that core's list of the phones and images comes a moment later: here it is kept back until the scene lets it come, as
// on a busy computer. The image is asked for meanwhile, once with nothing pressed after it (`window.__ngfxe.make`, the
// way of *Try it*) and once by its row's *Start* and the dialog's; and the same image kept twice (its file, then its
// die's folder) is made into the same phone from either. The page and the import's report are the harness's (`h`:
// e2e.mjs's `page` and `reportIn`).
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { clickSettled, modelView, newPhoneDialog, pressWhere, state, stateWhen, toModel } from "./drive.mjs";

/** The model whose page starts a family's module where the image's own page starts none. */
const APART = "RH-51";

/** How long a press is left with the list kept back before it is looked at, ms. */
const LEFT_MS = 1000;

/** Run before the page's scripts: every core but the page's first is heard up to its first list of the library, and that
 *  list and all it says after it, in order, once `__letCome` is called. `__kept`: how much waits. */
const KEEP_BACK = `(() => {
  const own = Object.getOwnPropertyDescriptor(Worker.prototype, "onmessage");
  const waiting = [];
  let keeping = true;
  let first = null;
  Object.defineProperty(Worker.prototype, "onmessage", {
    ...own,
    set(hear) {
      let late = false;
      own.set.call(this, typeof hear !== "function" ? hear : (e) => {
        if (e.data?.event?.type === "library") {
          first ??= this;
          late ||= first !== this;
        }
        if (late && keeping) waiting.push(() => hear.call(this, e));
        else hear.call(this, e);
      });
    },
  });
  window.__kept = () => waiting.length;
  window.__letCome = () => {
    keeping = false;
    for (const say of waiting.splice(0)) say();
  };
})()`;

/** The new phone's dialog as it stands (null: not open): the name, the image's line, whether it asks for a memory card,
 *  *Convert pages*, each section's line, and the options it holds. */
async function dialogNow(p) {
  const shown = await p.eval(`(() => {
    const d = document.querySelector("[data-new-phone]");
    return d && {
      name: d.querySelector('input[name="new_phone_name"]')?.value ?? null,
      made_from: d.querySelector("[data-made-from]")?.textContent ?? null,
      memory_card: d.querySelector('[data-config-row="memory_card"]') !== null,
      convert_pages:
        d.querySelector('[data-option="internet_content"] [role="radio"][aria-checked="true"]')?.getAttribute("value") ??
        null,
      sections: [...d.querySelectorAll("[data-config-section]")].map(
        (s) => s.dataset.configSection + ": " + (s.querySelector("[data-summary]")?.textContent ?? ""),
      ),
    };
  })()`);
  return shown && { ...shown, options: (await state(p)).draft };
}

/** What of a dialog makes the phone. */
const MAKES = ["name", "memory_card", "convert_pages", "options"];

/** What two dialogs differ in, by name. */
const differ = (a, b) => Object.keys(a).filter((k) => JSON.stringify(a[k]) !== JSON.stringify(b?.[k]));

export async function imageFacts({ page, reportIn, die, at }) {
  const { b, p, errors } = await page({ at, preload: KEEP_BACK });
  const folder = mkdtempSync(join(tmpdir(), "ngfxe-image-"));

  const row = (key) => `document.querySelector(${JSON.stringify(`li[data-image][data-key="${key}"]`)})`;
  const rowNow = (key) =>
    p.eval(`(() => {
      const li = ${row(key)};
      const start = li?.querySelector("button[data-start-new]");
      return li && {
        words: li.innerText.split("\\n")[0],
        facts: li.querySelector("[data-image-facts]")?.textContent ?? "",
        waits: start?.getAttribute("aria-busy") === "true",
      };
    })()`);
  const press = async (image) => {
    await modelView(p, "image");
    await until(() => p.eval(`!!${row(image.key)}`), 30000, `${image.key} on its model's page`);
    await pressWhere(
      p,
      "li[data-image] button[data-start-new]",
      `el.closest("li").dataset.key === ${JSON.stringify(image.key)}`,
      `${image.key}'s Start`,
      {
        taken: `!!document.querySelector("[data-new-phone]") ||
          ${row(image.key)}?.querySelector("button[data-start-new]")?.getAttribute("aria-busy") === "true" || null`,
      },
    );
  };
  /** The image's dialog on a page that has its list, given up again. */
  const settled = async (image) => {
    await toModel(p, image.product);
    await stateWhen(p, (s) => !s.dspBusy && !s.model.scanning, 120000, `the module of the ${image.model}`);
    await press(image);
    await newPhoneDialog(p, 60000);
    const seen = await dialogNow(p);
    await clickSettled(p, "[data-new-phone] button", "Cancel");
    await stateWhen(p, (s) => !s.flow.configuring, 10000, "the dialog given up");
    return seen;
  };
  /** The page loaded again on today's module, then at the image's own page (or, where that starts no module, at its page
   *  after `APART`'s) with the other core started and its list kept back. */
  const waiting = async (image) => {
    await p.eval(`localStorage.removeItem("ngfxe.family")`);
    await p.reload();
    await stateWhen(
      p,
      (s) => s.phase === "ready" && s.firmwareImages.some((i) => i.key === image.key),
      120000,
      "the page loaded again, with the image",
    );
    if (!image.apart) await toModel(p, APART);
    await toModel(p, image.product);
    await until(
      async () => ((await p.eval("window.__kept()")) > 0 && !(await state(p)).dspBusy) || null,
      120000,
      "the family's module started and its list kept back",
    );
  };
  const letCome = () => p.eval("window.__letCome()");
  /** What a phone was made with. */
  const phoneOf = (ph) => ({
    name: ph.name,
    card: ph.card_slot?.card ?? null,
    slot: ph.card_slot !== null,
    lle: ph.lle,
  });

  const rounds = {};
  const checks = {};
  try {
    // the import itself starts the family's module
    await letCome();
    const nand = join(dirname(die), "final.nand");
    await p.setFiles("ngfxe_open", existsSync(nand) ? [die, nand] : [die]);
    const image = (await reportIn(p, "the import's report")).firmwareImages.find((i) => i.why === null);
    if (!image) throw new Error("the die is not among the flash images");
    image.apart = (await p.eval(`localStorage.getItem("ngfxe.family")`)) !== null;
    const plain = await settled(image);
    const slot = (await state(p)).firmwareImages.find((i) => i.key === image.key).card_slot;
    rounds.settled = { image, slot, dialog: plain };
    checks.dialog_asks_for_the_card_of_a_slot = plain.memory_card === (slot === true);

    // asked for at once, with nothing pressed after it
    await waiting(image);
    await p.eval(`(() => {
      window.__made = null;
      void window.__ngfxe.make(${JSON.stringify(image.key)}, "At once").then((key) => (window.__made = { key }));
    })()`);
    await sleep(LEFT_MS);
    const none = (await state(p)).phones.length;
    await letCome();
    const { key } = await until(() => p.eval("window.__made"), 60000, "the phone asked for at once");
    const atOnce = await stateWhen(p, (s) => s.phones.some((ph) => ph.key === key), 30000, "that phone listed");
    const made = phoneOf(atOnce.phones.find((ph) => ph.key === key));
    rounds.at_once = { made, options: atOnce.draft };
    checks.at_once_made_with_its_card =
      none === 0 && made.slot === (slot === true) && made.card > 0 === (slot === true);
    checks.at_once_made_with_its_options = JSON.stringify(atOnce.draft) === JSON.stringify(plain.options);

    // the same image kept once more, as its die's folder
    const kept = join(folder, basename(dirname(dirname(die))), basename(dirname(die)));
    mkdirSync(kept, { recursive: true });
    for (const f of ["final.nor", "final.nand", "stamp.json"]) {
      const from = f === "final.nor" ? die : join(dirname(die), f);
      if (existsSync(from)) copyFileSync(from, join(kept, f));
    }
    await p.setFiles("ngfxe_folder", [dirname(kept)]);
    const twice = await until(
      async () => {
        const s = await state(p);
        const copies = s.firmwareImages.filter((i) => i.product === image.product);
        return copies.length === 2 && !s.model.scanning ? copies : null;
      },
      180000,
      "the image kept twice",
    );
    const copy = twice.find((i) => i.key !== image.key);
    const [first, second] = [await settled(image), await settled(copy)];
    rounds.twice = { keys: twice.map((i) => i.key), slots: twice.map((i) => i.card_slot), first, second };
    checks.both_copies_known = twice.every((i) => i.card_slot === slot);
    // a die's folder names its build too: its variant in the image's line, its revisions to choose from
    checks.both_copies_make_the_same_phone = !differ(first, second).some((k) => MAKES.includes(k));

    // its row's Start, then the dialog's
    await waiting(image);
    await press(image);
    await sleep(LEFT_MS);
    const held = { row: await rowNow(image.key), dialog: await dialogNow(p) };
    // a page that opens the dialog without the list is taken at its word: the phone is made of what it knows
    if (held.dialog === null) await letCome();
    await newPhoneDialog(p, 60000);
    const opened = await dialogNow(p);
    const before = (await state(p)).phones.map((ph) => ph.key);
    await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
    await sleep(LEFT_MS);
    await letCome();
    const started = await stateWhen(
      p,
      (s) => s.phone.open && s.phones.some((ph) => !before.includes(ph.key)),
      120000,
      "the phone its Start made, started",
    );
    const phone = phoneOf(started.phones.find((ph) => !before.includes(ph.key)));
    rounds.pressed = { held, dialog: opened, made: phone };
    // a family's image is not read yet: its Start waits, its row says so; a phone of today's is known, and opens at once
    checks.start_waits_for_what_it_needs = image.apart
      ? held.dialog === null &&
        held.row?.waits === true &&
        held.row.words === "Reading…" &&
        !/tested/.test(held.row.facts)
      : held.dialog !== null;
    checks.dialog_as_on_a_settled_page = differ(first, opened).length === 0;
    checks.started_with_its_card = phone.slot === (slot === true) && phone.card > 0 === (slot === true);
    checks.no_errors = errors.length === 0;
    return { ok: Object.values(checks).every(Boolean), checks, rounds, errors };
  } finally {
    await b.close();
    rmSync(folder, { recursive: true, force: true });
  }
}
