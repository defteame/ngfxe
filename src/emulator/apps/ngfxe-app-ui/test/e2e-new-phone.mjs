// SPDX-License-Identifier: MPL-2.0
// The new-phone scenes, run by `./e2e.mjs` on its page and options: a flash image's *Start* on its model's page (the
// row's outline action) and the new-phone dialog it opens (`start`); one setting changed in a closed section of the
// dialog, and the phone started with it (`configure`).

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  answerStop,
  askStop,
  clickSettled,
  modelView,
  newPhoneDialog,
  setOption,
  state,
  stateWhen,
  toHome,
  toModel,
  typeInto,
  pressWhere,
} from "./drive.mjs";

/** The scenes, on `page` (a fresh profile's page, `./e2e.mjs`'s) and `opt` (its options). */
export function newPhoneScenes({ page, opt }) {
  /** A flash image's row on its model's page (`image`: the page state's image). */
  function imageRow(image) {
    return `[...document.querySelectorAll("li[data-image]")].find((e) => e.dataset.image === ${JSON.stringify(image.key)} || e.dataset.key === ${JSON.stringify(image.key)})`;
  }

  /** Shows the image's row on its model's page and clicks its *Start* (the new-phone dialog). */
  async function imageStart(p, image) {
    await toModel(p, image.product);
    await modelView(p, image.source === "built" ? "package" : "image");
    const row = imageRow(image);
    await until(() => p.eval(`!!${row}`), 30000, `${image.key} on its model's page`);
    await pressWhere(p, "li[data-image] button[data-start-new]", `(${row}).contains(el)`, "the image's Start", {
      taken: `!!document.querySelector("[data-new-phone]") || null`,
    });
  }

  /** `start` (the mock): a phone made as someone who just wants to try one. A flash image's *Start* on its model's page
   *  (the row's outline action) opens the new-phone dialog (source, name, six closed sections each with its line,
   *  *Cancel* and *Start*), which is cancelled; then *Start* again and the dialog's *Start* make and start a phone with
   *  the defaults and its name, nothing more asked. `--shots DIR` keeps the row's picture and the dialog's. */
  async function start() {
    const shots = opt("--shots");
    // a person's window size when pictures are kept, else the browser's default
    const { b, p, errors, ready } = await page({ extra: shots ? ["--window-size=1280,860"] : [] });
    /** The page's picture as `name`.png in the shots' folder (with --shots). */
    const keep = async (name) => {
      if (!shots) return;
      mkdirSync(shots, { recursive: true });
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `${name}.png`), Buffer.from(data, "base64"));
    };
    try {
      const image = ready.firmwareImages.find((i) => i.why === null);
      if (!image) throw new Error("no firmware image that runs on this page");
      await toModel(p, image.product);
      await modelView(p, image.source === "built" ? "package" : "image");
      await until(() => p.eval(`!!${imageRow(image)}`), 30000, `${image.key} on its model's page`);
      // the row's one button that makes a phone: Start, its outline action, first, and none other beside it
      const rowFacts = await p.eval(`(() => {
        const li = ${imageRow(image)};
        const start = li.querySelector("button[data-start-new]");
        return {
          buttons: [...li.querySelectorAll("button")].map((x) => x.textContent.trim()),
          starts: li.querySelectorAll("button[data-start-new]").length,
          configure: li.querySelector("button[data-configure-new]") !== null,
          start_outline: start?.dataset.variant === "outline",
          height: start?.getBoundingClientRect().height ?? -1,
        };
      })()`);
      await keep("start-row");
      // Start: the new phone's dialog, over the model's page
      await imageStart(p, image);
      await newPhoneDialog(p);
      await sleep(300);
      const dialog = await p.eval(`(() => {
        const d = document.querySelector("[data-new-phone]");
        const body = d.querySelector("[data-new-phone-body]");
        const r = d.getBoundingClientRect();
        return {
          title: d.querySelector("h2")?.textContent ?? null,
          made_from: d.querySelector("[data-made-from]")?.textContent ?? null,
          name: d.querySelector('input[name="new_phone_name"]')?.value ?? null,
          // the name where the page has a mouse or a touchpad; else Start (no keyboard brought up unasked)
          focus: document.activeElement?.getAttribute("name") ?? document.activeElement?.textContent.trim() ?? null,
          fine: matchMedia("(any-pointer: fine)").matches,
          sections: [...d.querySelectorAll("[data-config-section]")].map((s) => ({
            id: s.dataset.configSection,
            open: s.hasAttribute("data-open"),
            changed: s.hasAttribute("data-changed"),
            line: s.querySelector("[data-summary]")?.textContent ?? null,
          })),
          buttons: [...d.querySelectorAll("button")].map((x) => x.textContent.trim()).filter((t) => t !== ""),
          sentence: d.querySelector("[data-ready]") !== null,
          within_window: r.top >= 0 && r.bottom <= window.innerHeight + 1,
          body_scrolls: body ? getComputedStyle(body).overflowY === "auto" : false,
        };
      })()`);
      await keep("start-dialog");
      const route = (await state(p)).route;
      // cancelled (nothing made), then Home, as a person comes back
      const kept = (await state(p)).phones.length;
      await clickSettled(p, "[data-new-phone] button", "Cancel");
      const gaveUp = await stateWhen(p, (s) => !s.flow.configuring, 10000, "the dialog given up");
      await toHome(p);
      // *Start* again, then the dialog's *Start*: a phone with the defaults and its name, started, nothing more asked
      const before = (await state(p)).phones.map((x) => x.key);
      await imageStart(p, image);
      await newPhoneDialog(p);
      await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
      const second = await stateWhen(
        p,
        (s) => s.phone.open && s.phone.state === "running",
        120000,
        "the phone the dialog's Start made running",
      );
      const made = second.phones.find((x) => !before.includes(x.key)) ?? null;
      const asked = await p.eval(`!!document.querySelector('[role="dialog"], [role="alertdialog"]')`);
      await askStop(p);
      await answerStop(p, "Stop");
      await stateWhen(p, (s) => !s.phone.open && s.route === "home", 60000, "Home after Stop");
      const mediaLine = dialog.sections.find((x) => x.id === "media")?.line ?? "";
      const checks = {
        row_one_start:
          rowFacts.buttons[0] === "Start" &&
          !rowFacts.buttons.includes("Configure and start") &&
          rowFacts.starts === 1 &&
          !rowFacts.configure &&
          rowFacts.start_outline,
        row_start_shown: rowFacts.height > 0,
        dialog_over_the_model_page: route === "model" && dialog.title === "New phone instance",
        // the flash image in a line: its firmware, its revision where it has one, its size
        dialog_says_from_what: /^\S.* · \d+(\.\d)? [KMGT]?B$/.test(dialog.made_from ?? ""),
        dialog_named_and_focused:
          (dialog.name ?? "") !== "" && dialog.focus === (dialog.fine ? "new_phone_name" : "Start"),
        dialog_sections_closed:
          dialog.sections.length === 6 && dialog.sections.every((s) => !s.open && !s.changed && (s.line ?? "") !== ""),
        dialog_says_the_media_default:
          /microphone: ask when used/.test(mediaLine) && /camera: ask when used/.test(mediaLine),
        dialog_cancel_and_start: JSON.stringify(dialog.buttons.slice(-2)) === JSON.stringify(["Cancel", "Start"]),
        dialog_no_other_way: !dialog.sentence && !dialog.buttons.some((t) => /Customize|^Create/.test(t)),
        dialog_in_the_window: dialog.within_window && dialog.body_scrolls,
        given_up_nothing_made: !gaveUp.flow.configuring && gaveUp.phones.length === kept,
        start_made_one:
          made !== null && made.image === image.key && made.name === dialog.name && second.model.selected === made.key,
        start_asked_nothing: !asked,
        no_errors: errors.length === 0,
      };
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        row: rowFacts,
        dialog,
        made: made?.name ?? null,
        ...(errors.length > 0 ? { errors } : {}),
      };
    } finally {
      await b.close();
    }
  }

  /** `configure` (the mock): a flash image's *Start*, its dialog, one setting changed in a closed section (the sound
   *  off, its section opened by its heading): marked as changed, its line saying so once closed; the name typed, the
   *  dialog's *Start*: the phone runs, made with the setting and the name. */
  async function configure() {
    const { b, p, errors, ready } = await page();
    try {
      const image = ready.firmwareImages.find((i) => i.why === null);
      if (!image) throw new Error("no firmware image that runs on this page");
      await imageStart(p, image);
      await newPhoneDialog(p);
      const media = '[data-new-phone] [data-config-section="media"]';
      const facts = () =>
        p.eval(`(() => {
          const s = document.querySelector(${JSON.stringify(media)});
          return {
            open: s.hasAttribute("data-open"),
            changed: s.hasAttribute("data-changed"),
            mark: !!s.querySelector("[data-changed-mark]"),
            line: s.querySelector("[data-summary]")?.textContent ?? null,
          };
        })()`);
      const closed = await facts();
      // the sound off: its section opened by its heading (setOption opens a closed one as a person does), then closed
      await setOption(p, "sound", false);
      const opened = await facts();
      await clickSettled(p, `${media} h3 button`, "");
      await until(async () => ((await facts()).open ? null : true), 5000, "the media section closed");
      const changed = await facts();
      await typeInto(p, "new_phone_name", "Quiet phone");
      const before = (await state(p)).phones.map((x) => x.key);
      await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
      const run = await stateWhen(
        p,
        (s) => s.phone.open && s.phone.state === "running" && s.phones.some((x) => !before.includes(x.key)),
        120000,
        "the configured phone running",
      );
      const made = run.phones.find((x) => !before.includes(x.key)) ?? null;
      const checks = {
        closed_at_first: !closed.open && !closed.changed && /^Sound on/.test(closed.line ?? ""),
        opened_by_its_heading: opened.open,
        marked_changed: changed.changed && changed.mark && /^Sound off/.test(changed.line ?? ""),
        started_at_once: run.phone.open && run.model.selected === made?.key,
        made_as_configured: made?.name === "Quiet phone" && run.draft?.sound === false,
        dialog_gone: !run.flow.configuring,
        no_errors: errors.length === 0,
      };
      await askStop(p);
      await answerStop(p, "Stop");
      await stateWhen(p, (s) => !s.phone.open && s.route === "home", 60000, "Home after Stop");
      return {
        ok: Object.values(checks).every(Boolean),
        checks,
        closed,
        changed,
        made: made?.name ?? null,
        ...(errors.length > 0 ? { errors } : {}),
      };
    } finally {
      await b.close();
    }
  }

  return { start, configure };
}
