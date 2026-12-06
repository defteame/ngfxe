// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `ota` scene (run with its runner's helpers): a Java app offered over the air as a person offers it, found
// where the dialog says, installed and opened by the phone, and still offered after a reload.

import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { until } from "../../../../../tools/browser/cdp.mjs";
import {
  chooseSegment,
  click,
  configure,
  guestMs,
  guestWait,
  menuAway,
  powerOn,
  saveConfig,
  screen,
  screenMoved,
  setOption,
  settledCentre,
  state,
  step,
  takesSettingsNote,
  tapPhone,
} from "./drive.mjs";

/** Each product's walk, as the scenarios walk it (tests/scenarios/menus/): the clock and the date set (the browser asks
 *  for the date first, "Set date first"), the way to the operator's home page the dialog names, and the first app's
 *  link opened, the download taken, the app saved and opened ("Open now?", yes). A step is a key, `[key, n]` a key
 *  pressed n times, `{ type }` digits typed, `{ note: true }` a note that goes by itself (a key on it is spent), or
 *  `{ still: true }` the screen holding still (a page or a download in). */
const WALKS = {
  // the 6220 06.34 (`set-clock-rh20-0634`, `settings-cp`, `ota-link`, `ota-install-rh20`): Settings (the fourth) ›
  // Time and date settings (its fourth) › Clock › Set the time, its time zone, then Date › Set the date; Menu ›
  // Services (the eleventh) › Home (its first)
  "RH-20": {
    clock: ["lsk", ["down", 3], "lsk", ["down", 3], "lsk", "lsk", "down", "lsk", { type: "1000" }, "lsk", "lsk"].concat(
      [{ note: true }, "down", "lsk", "down", "lsk", { type: "23092026" }, "lsk", { note: true }, "end"],
    ),
    home: ["lsk", ["down", 10], "lsk", "lsk"],
    install: ["lsk", "lsk", { still: true }, "lsk", { still: true }, "lsk"],
    again: [],
  },
  // the 3220 06.22 (`set-clock-rh37`, `browser-home`, `ota-link`, `ota-install-rh37`): Settings › Time and date
  // settings (the seventh) as the 6220's; Menu › Web (the ninth) › Home; the download first asks whether to take an app
  // of unknown source
  "RH-37": {
    clock: [
      "select",
      ["down", 3],
      "select",
      ["down", 6],
      "select",
      "select",
      "down",
      "select",
      { type: "1000" },
    ].concat([
      "select",
      "select",
      { note: true },
      "down",
      "select",
      "down",
      "select",
      { type: "23092026" },
      "select",
      { note: true },
      "end",
    ]),
    home: ["select", ["down", 8], "select", "select"],
    // the settings saved again: "Activate saved configuration settings?", yes, for the apps it lists (Web, Multimedia
    // msg., both marked): Done
    again: ["lsk", { still: true }, "rsk", { still: true }],
    install: ["select", { still: true }, "lsk", { still: true }, "select", { still: true }, "lsk"],
  },
};

/** A Java app over the air in the web app (--die: the 6220's 06.34 or the 3220's 06.22; --jad and --jar: Hello's
 *  files), as a person offers it. The operator network on with *Convert pages* on (`--content`, adapted by default);
 *  the phone started; *Java app over the air…* from the Phone menu (Actions › Network's command), whose words say
 *  before Offer where the app appears (the scene returns them, `--home` the way they must name); Hello's descriptor and
 *  archive picked and offered, the core's answer naming its address; the operator's settings saved, the clock and the
 *  date set; the home page opened the way the dialog names, Hello's link, its download taken and saved, "Open now?"
 *  yes; a screenshot's `--region` hash of Hello's form, for the caller to hold to the `internet-ota` scenario's
 *  `hello`. The suite's two files are in the phone's folder in this browser's storage. Then the page reloaded and the
 *  phone started again: the home page, opened the same way, is the same picture, Hello's link on it. */
export async function otaScene({ opt, page, importDie, downloads, regionHash, stillScreen, answerSettings }) {
  const jad = opt("--jad");
  const jar = opt("--jar");
  if (!jad || !jar) throw new Error("ota needs --jad FILE --jar FILE");
  const home = opt("--home", null);
  const content = opt("--content", "adapted");
  const region = opt("--region", "0,12,128,100").split(",").map(Number);
  const dir = process.env.NGFXE_TEST_TMP ?? tmpdir();
  const { b, p, errors } = await page();
  const dl = await downloads(b);
  const snap = async (name) =>
    writeFileSync(join(dir, `ngfxe-ota-${name}.png`), Buffer.from(await screen(p), "base64"));
  // the log's lines as they come (the page keeps its last 40)
  const seen = new Set();
  const look = async () => {
    for (const l of (await state(p))?.log ?? []) seen.add(l);
  };
  /** A step of a walk. */
  const walk = async (steps) => {
    for (const s of steps) {
      if (typeof s === "string") await step(p, s, 1000);
      else if (Array.isArray(s)) for (let i = 0; i < s[1]; i++) await step(p, s[0], 300);
      else if (s.still) await stillScreen(p, 3000, 120000);
      else if (s.note) {
        await screenMoved(p, await screen(p), 4000);
        await guestWait(p, await guestMs(p), 500);
      } else for (const d of s.type) await tapPhone(p, d);
      await look();
    }
  };
  // what the scene has seen so far, said with a failure
  const got = {};
  try {
    const row = await importDie(p);
    const product = row.image.product;
    const w = WALKS[product];
    if (!w) throw new Error(`${product}: no walk to the operator's home page here (WALKS)`);
    await configure(p);
    await setOption(p, "network", true);
    await chooseSegment(p, "internet_content", content);
    await saveConfig(p);
    await powerOn(p);
    // the dialog, from the Phone menu (the same command as Actions › Network's): where the app appears, said before
    // Offer
    await click(p, '[role="menuitem"]', "Phone");
    const item = await settledCentre(p, '[role="menuitem"]', "Java app over the air…");
    await p.click(item.x, item.y);
    // the dialog: the one holding the descriptor's picker (the menu may be a sheet, a dialog too)
    const dialog = `[...document.querySelectorAll('[role="dialog"]')].find((d) => d.querySelector('input[name="jad"]'))`;
    const words = await until(
      () =>
        p.eval(`(() => {
          const d = ${dialog};
          const said = d === undefined ? null : document.getElementById(d.getAttribute("aria-describedby") ?? "");
          return said?.textContent ?? null;
        })()`),
      10000,
      "the dialog's words",
    );
    got.words = words;
    for (const [name, file] of [
      ["jad", jad],
      ["jar", jar],
    ]) {
      await p.eval(`document.querySelector('input[name="${name}"]').id = "e2e_ota_${name}"`);
      await p.setFiles(`e2e_ota_${name}`, [file]);
    }
    await until(
      () => p.eval(`(${dialog})?.querySelector('button[type="submit"]')?.disabled === false || null`),
      10000,
      "Offer, both files read",
    );
    await click(p, 'button[type="submit"]', "Offer");
    const answered = await until(
      async () => {
        const n = (await state(p))?.notice?.text ?? "";
        return n.startsWith("Offered at") || n.startsWith("The suite was not offered") ? n : null;
      },
      60000,
      "the operator's answer",
    );
    got.answered = answered;
    await menuAway(p);
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    // the operator's settings, then the clock
    await guestWait(p, 0, 20000);
    await answerSettings(p, { idle: await stillScreen(p), note: takesSettingsNote(product) });
    await stillScreen(p);
    await walk(w.clock);
    await stillScreen(p);
    await snap("1-clock");
    // the home page the dialog names, Hello's link, the app taken and opened; a screenshot's region of each
    const shot = async () => {
      const scale = (await state(p)).phone.scale;
      await click(p, '[role="menuitem"]', "Emulator");
      await click(p, '[role="menuitem"]', "Screenshot");
      return regionHash(readFileSync(await dl.wait(".png")), scale, region);
    };
    await walk(w.home);
    await stillScreen(p, 3000, 120000);
    await snap("2-home");
    const homePage = await shot();
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    await walk([["down", 2]]);
    await snap("3-link");
    await walk(w.install);
    await stillScreen(p, 3000, 120000);
    await snap("4-hello");
    await look();
    const log = [...seen];
    const hello = await shot();
    got.hello = hello;
    // the suite as this browser keeps it with the phone, by the name the operator's server gave it
    const folder = (await state(p)).phone.folder.replace(/^this browser's /, "");
    const name = /^Offered at http:\/\/apps\.operator\/([^ ]+)\.jad:/.exec(answered)?.[1] ?? "";
    const kept = {};
    for (const [ext, file] of [
      ["jad", jad],
      ["jar", jar],
    ]) {
      const want = createHash("sha256").update(readFileSync(file)).digest("hex");
      const have = await p
        .eval(`window.__ngfxe.hash(${JSON.stringify(`${folder}/ota/${name}.${ext}`)})`)
        .catch(() => null);
      kept[ext] = have?.sha256?.toLowerCase() === want;
    }
    // a reload: the phone started again finds Hello still on the operator's home page, the way the dialog named
    const before = await p.eval("performance.timeOrigin");
    await p.reload();
    await until(
      async () => {
        const fresh = await p.eval("performance.timeOrigin").catch(() => before);
        const s = fresh === before ? null : await state(p).catch(() => null);
        return s && s.phase === "ready" && !s.model.scanning ? true : null;
      },
      60000,
      "the app after the reload",
    );
    await powerOn(p);
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    await guestWait(p, 0, 20000);
    // the operator's settings come again with the new session: saved again where they do
    const noteAgain = await answerSettings(p, { idle: await stillScreen(p), note: takesSettingsNote(product) }).then(
      () => true,
      () => false,
    );
    await stillScreen(p);
    if (noteAgain) await walk(w.again);
    await walk(w.home);
    await stillScreen(p, 3000, 120000);
    await snap("5-home-again");
    const homeAgain = await shot();
    const fetched = (re) => log.some((l) => re.test(l));
    const checks = {
      said_where: words !== null && words.includes("The app appears on the operator's home page"),
      named_the_way: home === null || (words ?? "").includes(`then open ${home}.`),
      offered: answered.startsWith("Offered at http://apps.operator/"),
      descriptor_fetched: fetched(/GET http:\/\/apps\.operator\/[^ ]+\.jad -> 200 OK/),
      archive_fetched: fetched(/GET http:\/\/apps\.operator\/[^ ]+\.jar -> 200 OK/),
      kept_files: kept.jad && kept.jar,
      kept_on_home: homeAgain === homePage,
    };
    return {
      ok: Object.values(checks).every(Boolean) && errors.length === 0,
      checks,
      words,
      answered,
      hello,
      home: [homePage, homeAgain],
      net: log.filter((l) => l.includes("apps.operator")),
      errors,
    };
  } catch (e) {
    await snap("failed").catch(() => {});
    await p
      .send("Page.captureScreenshot", { format: "png" })
      .then(({ data }) => writeFileSync(join(dir, "ngfxe-ota-failed-page.png"), Buffer.from(data, "base64")))
      .catch(() => {});
    const s = await state(p).catch(() => null);
    got.net = [...seen].filter((l) => l.includes("apps.operator"));
    throw new Error(
      `${e.message}; so far ${JSON.stringify(got)}; the log's end: ${JSON.stringify((s?.log ?? []).slice(-12))}`,
      { cause: e },
    );
  } finally {
    await b.close();
    dl.remove();
  }
}
