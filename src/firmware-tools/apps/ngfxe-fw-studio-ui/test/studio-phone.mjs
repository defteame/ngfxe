// SPDX-License-Identifier: MPL-2.0
// A phone's flash image in the firmware studio, driven as a person does, shared by studio-e2e.mjs (browser) and
// studio-desktop-e2e.mjs (desktop). The image is the made one `ngfxe-testkit` synthesises (`synth::album`, never a
// firmware byte). The steps: its files listed at once, the deleted one among them; a picture chosen, drawn by the page
// and saved as its bytes are; every file in one zip, the deleted one not among them; the image held against the die.

import { basename } from "node:path";
import { readFileSync } from "node:fs";

import { until } from "../../../../../tools/browser/cdp.mjs";

/** The files a zip lists in its directory, by name. */
function zipNames(zip) {
  const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 5, 6]));
  if (end < 0) throw new Error("not a zip");
  const names = [];
  let at = zip.readUInt32LE(end + 16);
  for (let i = zip.readUInt16LE(end + 10); i > 0; i--) {
    const [name, extra, comment] = [28, 30, 32].map((o) => zip.readUInt16LE(at + o));
    names.push(zip.toString("utf8", at + 46, at + 46 + name));
    at += 46 + name + extra + comment;
  }
  return names;
}

/** The steps over the page `p` and its driver `d` (`studioDriver`), the die open already: `phone` the image's path,
 *  `picture` that of its `Sunset.png`'s bytes, `die` the die's row; `open(path)` hands the page a file as the host's
 *  person does, and `saved(suffix, press)` presses a Save and gives the file's bytes. Returns what they came to. */
export async function phoneSteps(p, d, { phone, picture, die, open, saved, timeoutMs }) {
  const image = basename(phone);
  await open(phone);
  const within = (rows) => rows.slice(rows.indexOf(image));
  await d.when((s) => s.rows.includes(image) && within(s.rows).includes("Files"), "the phone's image");
  await d.row(image);
  await d.button("Contents");
  // the list draws the rows in view: the deleted one found by its name
  const filter = (words) =>
    p.eval(`(() => {
      const field = document.querySelector('input[aria-label="Filter the files"]');
      if (!field) return false;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(field, ${JSON.stringify(words)});
      return field.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
  await until(() => filter("Holiday"), timeoutMs, "its files listed");
  await until(
    async () => /Holiday\.png\s*Deleted on the phone/.test(await d.text()),
    timeoutMs,
    "the deleted file among them",
  );
  await filter("");
  const row = await d.place('[role="grid"][aria-label="Files"] [role="row"]', "Sunset.png", false, "the picture's row");
  await p.click(row.x, row.y);
  const drawn = await until(
    () =>
      p.eval(`(() => {
        const e = document.querySelector('[data-slot="preview"] canvas, [data-slot="preview"] img');
        const w = e ? (e.naturalWidth ?? e.width) : 0;
        return w > 0 ? [w, e.naturalHeight ?? e.height] : null;
      })()`),
    timeoutMs,
    "the picture drawn",
  );
  if (drawn.join() !== "176,132") throw new Error(`the picture is drawn ${drawn.join(" by ")}`);
  const got = await saved("Sunset.png", () => d.button("Save…"));
  if (!got.equals(readFileSync(picture))) throw new Error(`the picture saved is not its ${got.length} bytes`);

  const zip = await saved(".zip", async () => {
    await d.button("Save all…");
    const save = await d.place('[role="dialog"] button', "Save…", true, "the dialog's Save…");
    await p.click(save.x, save.y);
  });
  const names = zipNames(zip);
  if (!names.some((n) => n.endsWith("Gallery/Graphics/Sunset.png"))) throw new Error(`the zip has ${names.join(", ")}`);
  if (names.some((n) => n.includes("Holiday"))) throw new Error("the deleted picture is in the zip");

  await d.button("Compare with…");
  const other = await d.place('[role="menuitem"], [role="dialog"] button', die, false, "the die to compare with");
  await p.click(other.x, other.y);
  await until(() => p.eval(`!!document.querySelector('[aria-label="Files that differ"]')`), timeoutMs, "what differs");
  const differ = await p.eval(`document.querySelector('[aria-label="Files that differ"]').rows.length - 1`);
  return { drawn, picture: got.length, zip: names.length, differ };
}
