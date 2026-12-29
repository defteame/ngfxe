// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `export-names` scene: *Export phone*'s zip comes back in as the phone under any name, since an import knows
// it by its contents, never its name (`ngfxe-app-driver`'s `exported`, one rule for both hosts). The phone is exported,
// stopped and deleted; then its zip comes in four ways under three names, each time back among the phones with its
// memory (never as a flash image), then deleted for the next:
// - by the images' own picker under a browser-made name (a GUID, no extension), which only the core's rule tells from a
//   flash image;
// - by *Import phone instance…* as `my phone backup.zip`;
// - dropped on the page under the download's name;
// - dropped on the page under the GUID: the drop router sends it to the phones by its central directory, not to the
//   content installer by its first bytes (a JAR's).
//
// The page, the die's phone and the downloads are the harness's (`h`: e2e.mjs's `page`, `importDie`, `downloads`).
import { copyFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { answerStop, askStop, clickSettled, phoneMenu, powerOn, pressTaken, state, stateWhen } from "./drive.mjs";
import { goneAtEnd } from "./gone-at-end.mjs";

/** The ways: each one's name for the zip and how it comes in. */
function ways(suggested) {
  return [
    { name: "3f2b8c1e-9d4a-4c6b-8e2f-7a1d5b9c0e34", how: "images" },
    { name: "my phone backup.zip", how: "instance" },
    { name: suggested, how: "drop" },
    { name: "3f2b8c1e-9d4a-4c6b-8e2f-7a1d5b9c0e34", how: "drop" },
  ];
}

/** `file` taken in by `how`: dropped on the page (Chrome's own drag through the DevTools), or by a picker. */
async function takeIn(p, how, file) {
  if (how === "drop") {
    const data = { items: [], files: [file], dragOperationsMask: 1 };
    for (const type of ["dragEnter", "dragOver", "drop"]) {
      await p.send("Input.dispatchDragEvent", { type, x: 200, y: 200, data });
    }
  } else {
    await p.setFiles(how === "instance" ? "ngfxe_instance" : "ngfxe_open", [file]);
  }
}

/** Deletes the phone `name` from Home (its card's menu, Delete…, Delete it) and waits until it is gone. Both hosts'
 *  scenes use it. */
export async function deletePhone(p, key, name) {
  await phoneMenu(p, name, "Delete");
  await clickSettled(p, '[role="alertdialog"] button', "Delete it");
  await until(
    async () => {
      const s = await state(p);
      return s && !s.model.scanning && !s.phones.some((x) => x.key === key) ? true : null;
    },
    60000,
    `${name} deleted`,
  );
}

export async function exportNames(h) {
  const { b, p, errors } = await h.page();
  const dl = await h.downloads(b);
  const dir = goneAtEnd(mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-names-")));
  try {
    const made = await h.importDie(p);
    await powerOn(p, 30_000_000);
    await pressTaken(p, '[role="menuitem"]', "Emulator", {
      what: "the menu bar's Emulator",
      taken: `[...document.querySelectorAll('[role="menu"] [role="menuitem"]')].some((e) => e.textContent.includes("Export phone instance")) || null`,
    });
    const handed = JSON.stringify((await state(p)).downloads);
    await pressTaken(p, '[role="menuitem"]', "Export phone instance", {
      what: "Export phone instance…",
      taken: `!!document.querySelector("[data-export-instance]") || null`,
    });
    await pressTaken(p, "[data-export-instance-run]", "", {
      what: "Export phone instance's Export",
      taken: (s) => JSON.stringify(s?.downloads) !== handed || null,
      refusal: true,
    });
    const file = await dl.wait(".zip");
    // the instance stopped and deleted: each way brings it back from its zip alone
    await askStop(p);
    await answerStop(p, "Stop and delete this phone instance");
    await stateWhen(
      p,
      (s) => !s.phone.open && !s.closing && s.removing === null && !s.phones.some((x) => x.key === made.key),
      180000,
      "the instance deleted",
    );
    const taken = [];
    for (const [i, w] of ways(basename(file)).entries()) {
      // each in its own folder, so the name is the file's own, as a person's would be
      const at = join(dir, String(i));
      mkdirSync(at);
      const named = join(at, w.name);
      copyFileSync(file, named);
      // the page before this way: its flash images and its last words on Home
      const ahead = await state(p);
      const images = ahead.firmwareImages.map((im) => im.key);
      const words = ahead.message;
      await takeIn(p, w.how, named);
      // until it is back with its memory, came in as anything else (a new flash image), or was refused as phone content
      // ("… not installed": a drop routed as a JAR)
      const refused = (x) => x.message !== words && /not installed/.test(x.message?.text ?? "");
      const s = await until(
        async () => {
          const x = await state(p);
          if (!x || x.model.scanning) return null;
          const back = x.phones.find((ph) => ph.key === made.key);
          const other = x.firmwareImages.filter((im) => !images.includes(im.key));
          return (back?.memory && back.why === null) || other.length > 0 || refused(x) ? x : null;
        },
        120000,
        `the zip taken in as ${w.name} (${w.how})`,
      ).catch(() => null);
      const row = s?.phones.find((ph) => ph.key === made.key) ?? null;
      taken.push({
        how: w.how,
        name: w.name,
        back: row !== null && row.memory === true && row.why === null,
        as_image: (s?.firmwareImages ?? []).filter((im) => !images.includes(im.key)).map((im) => im.key),
        refused: s !== null && refused(s) ? (s.message?.text ?? null) : null,
        report: s?.report ?? null,
      });
      if (row !== null) await deletePhone(p, made.key, row.name);
      // the deletion's toast gone before the next way (it covers Home's corner for a few seconds)
      await sleep(500);
    }
    const checks = {
      exported: taken.length === 4,
      each_back_with_its_memory: taken.every((t) => t.back),
      never_a_flash_image: taken.every((t) => t.as_image.length === 0),
      never_refused_as_content: taken.every((t) => t.refused === null),
      said_taken_in: taken.every((t) => t.report?.phones === 1),
      no_errors: errors.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), checks, file: basename(file), taken, errors };
  } finally {
    await b.close();
    dl.remove();
    rmSync(dir, { recursive: true, force: true });
  }
}
