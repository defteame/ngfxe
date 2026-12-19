// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `cable-turns` scene: what a person asks of a real phone's cable while something else waits. Two business cards
// and a calendar entry wait in the install queue for the phone's infrared to be turned on: the contacts are read meanwhile,
// and nothing says that an install is in the way. A text comes, and the phone is stopped and started: its messages, opened
// at once, wait while it starts and then have the text, which the phone keeps on its SIM card, and the templates that came
// with the phone apart. Started again, *Export all content* asked for at once has the text too, and says nothing is missing.
// The page, the die's phone and the downloads are the harness's (`h`); `shots`: a folder for what the page showed (emulator
// output: outside the repository).
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { click, clickSettled, menuSection, powerOn, state, stop, untilMachine } from "./drive.mjs";
import { zipEntries } from "./zip-entries.mjs";

const TEXT = "Bring the blue rope.";
/** The templates' heading in the export's page. */
const TEMPLATES = '<h2 id="templates">';
const crlf = (lines) => `${lines.join("\r\n")}\r\n`;
const card = (name, number) => crlf(["BEGIN:VCARD", "VERSION:2.1", `N:${name}`, `TEL:${number}`, "END:VCARD"]);
const ENTRY = crlf([
  "BEGIN:VCALENDAR",
  "VERSION:1.0",
  "BEGIN:VEVENT",
  "SUMMARY:Boat trip",
  "DTSTART:20261212T100000",
  "DTEND:20261212T110000",
  "END:VEVENT",
  "END:VCALENDAR",
]);

/** A list that was opened: how it stands, what it says, its conversations; null before it shows. */
const LIST = `(() => {
  const at = document.querySelector("[data-personal]");
  if (at === null) return null;
  return {
    reading: document.querySelector("[data-list-reading]")?.textContent ?? null,
    ended: document.querySelector("[data-list-ended]")?.textContent ?? null,
    read: document.querySelector("[data-list-read]") !== null,
    notes: [...at.querySelectorAll('[role="note"]')].map((x) => x.textContent),
    talks: [...at.querySelectorAll("li[data-talk]")].map((x) => x.textContent),
    templates: Number(at.querySelector("[data-templates]")?.dataset.templates ?? 0),
  };
})()`;

/** `kind`'s list opened and read: how long it took, every word it said meanwhile, and how it ended. */
async function opened(p, kind, limit) {
  const row = `[data-files-kind="${kind}"]`;
  await until(() => p.eval(`document.querySelector('${row}') !== null || null`), 60000, `${kind} in the list`);
  await clickSettled(p, row, "");
  const t = Date.now();
  const said = [];
  const list = await until(
    async () => {
      const l = await p.eval(LIST);
      const words = l?.reading?.replace(/Cancel$/, "").trim();
      if (words && !/\d/.test(words) && !said.includes(words)) said.push(words);
      return l !== null && l.reading === null && (l.read || l.ended !== null) ? l : null;
    },
    limit,
    `the ${kind} read`,
  );
  return { ms: Date.now() - t, said, ...list };
}

const onTheNetwork = (p) =>
  untilMachine(
    p,
    async () =>
      (await p.eval(
        `[...document.querySelectorAll("[data-menu-scroll] button")].some((b) => b.textContent.startsWith("Incoming text message") && !b.disabled) || null`,
      )) && (await state(p)),
    "the phone on the network",
  );

export async function cableTurnsScene(h) {
  const { b, p, errors } = await h.page();
  const dl = await h.downloads(b);
  const dir = join(tmpdir(), `ngfxe-cable-turns-${process.pid}`);
  mkdirSync(dir, { recursive: true });
  const shot = async (name) => {
    if (!h.shots) return;
    await sleep(400);
    mkdirSync(h.shots, { recursive: true });
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(h.shots, `${name}.png`), Buffer.from(data, "base64"));
  };
  const stages = async () => (await state(p)).content.items.map((i) => i.stage);
  const seen = {};
  try {
    await h.importDie(p);
    await powerOn(p, 1);
    await menuSection(p, "actions");
    await onTheNetwork(p);

    // three things that go by infrared, which is off
    const files = [
      ["anna.vcf", card("Virtanen;Anna", "+15550101")],
      ["mikko.vcf", card("Laine;Mikko", "+15550102")],
      ["boat.vcs", ENTRY],
    ].map(([name, text]) => {
      const at = join(dir, name);
      writeFileSync(at, text);
      return at;
    });
    await p.setFiles("ngfxe_install", files);
    await until(
      async () => ((await stages())[0] === "waiting_link" ? true : null),
      30000,
      "a card waiting for infrared",
    );
    await menuSection(p, "files");
    seen.contacts = await opened(p, "contacts", 60000);
    seen.queue = await stages();
    await shot("contacts-while-cards-wait");
    await click(p, "[data-files-back]", "");

    // a text, then the phone stopped and started, and its messages opened at once
    await menuSection(p, "actions");
    await clickSettled(p, "[data-menu-scroll] button", "Incoming text message");
    await clickSettled(p, 'textarea[name="text"]', "");
    await p.send("Input.insertText", { text: TEXT });
    await clickSettled(p, '[role="dialog"] button[type="submit"]', "Send");
    await sleep(15000);
    await stop(p);
    await powerOn(p, 1);
    await menuSection(p, "files");
    const read = opened(p, "messages", 120000);
    await until(
      async () => ((await p.eval(LIST))?.reading ?? "").includes("starting") || null,
      30000,
      "that it starts",
    ).then(
      () => shot("messages-while-it-starts"),
      (e) => (seen.never_waited = String(e)),
    );
    seen.messages = await read;
    await shot("messages-after-the-start");

    // and everything, asked for as it starts
    await stop(p);
    await powerOn(p, 1);
    await menuSection(p, "files");
    const back = `document.querySelector("[data-files-back]") !== null`;
    while (await p.eval(back)) await click(p, "[data-files-back]", "");
    await until(
      () => p.eval(`document.querySelector("[data-files-read]")?.dataset.filesRead === "ready" || null`),
      60000,
      "its files",
    );
    await click(p, "[data-files-head] [data-export-files]", "");
    await until(() => p.eval(`!!document.querySelector("[data-export-kind]") || null`), 30000, "what to export");
    await click(p, "[data-export-run]", "");
    seen.export = await until(
      () => p.eval(`document.querySelector("[data-export-done]")?.textContent ?? null`),
      180000,
      "the export's end",
    );
    await shot("export-after-the-start");
    const zip = zipEntries(readFileSync(await dl.wait(".zip")));
    const inside = (name) => zip.find((e) => e.name === name)?.data.toString("utf8") ?? "";
    seen.readme = inside("README.txt");
    const page = inside("Messages/Conversations.html");
    const checks = {
      contacts_read_while_cards_wait: seen.contacts.read && seen.contacts.ms < 30000,
      nothing_says_an_install_has_the_cable: !seen.contacts.said.some((w) => /install/.test(w)),
      the_cards_still_wait: seen.queue[0] === "waiting_link" && seen.queue.length === 3,
      says_the_phone_is_starting: seen.messages.said.some((w) => /still starting/.test(w)),
      the_text_on_the_card_is_there: seen.messages.talks.some((t) => t.includes(TEXT)),
      nothing_said_of_the_card: seen.messages.notes.length === 0,
      templates_apart: seen.messages.templates > 0 && !seen.messages.talks.some((t) => t.startsWith("Templates")),
      none_without_a_number: !seen.messages.talks.some((t) => t.startsWith("Without a number")),
      export_has_the_text: page.includes(TEXT),
      export_has_the_templates_last: page.includes(TEMPLATES) && page.lastIndexOf("<h2") === page.indexOf(TEMPLATES),
      export_misses_nothing: !/SIM card/.test(seen.export) && !/SIM card keeps/.test(seen.readme),
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, seen, errors };
  } finally {
    rmSync(dir, { recursive: true, force: true });
    dl.remove();
    await b.close();
  }
}
