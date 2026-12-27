// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `card-delete` scene (on a page that offers the models still being brought up; `--die`: a 6230's, its NAND
// beside it): files deleted from a running 6230's memory card in Phone content, as a person does. A new phone instance
// with its empty card of 32 MB, started; two MP3s of some megabytes each (`--card-mp3 A,B`) put on the card from its
// folder (asked, the phone off, the card written, the phone on again); the phone left to settle at its idle screen; then
// the first deleted by its row's bin, the second by its row chosen and *Delete…* at the foot with the phone's own menu
// open, and the first put on the card again and deleted while the phone is still starting. Each delete must end within
// a minute of the phone's time with the file gone from the list, the foot back to its buttons and the phone on and
// running all along (its badge never Off, its time moving). What the page said meanwhile (the foot's words and what
// they wait for, the badge, whether the phone is on, its time) is kept as a timeline, with a shot after each step
// (`--shots DIR`, PNGs, and `delete.json`).
//
// The `install-cancel` scene (`cardDeleteScene`'s `cancel`): on the same new phone, a large MP3 and a short one
// (`--card-mp3 LARGE,SHORT`) added to the install queue; the large one cancelled while it is sent over the cable, the
// short one then installed, and the large one not among the phone's music; both added again and *Cancel all* pressed
// while the large one is sent, which takes the short one off the list, then the large one cancelled by its ×. What was
// cancelled stands under *Not sent*, to be sent again. The phone must run on throughout (`cancel.json`).

import { writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  clickSettled,
  create,
  imageStartTaken,
  menuSection,
  newPhoneDialog,
  pressPhone,
  pressWhere,
  state,
  toModel,
  untilMachine,
} from "./drive.mjs";

/** A desktop's window: the menu stands beside the phone. */
const DESK = "--window-size=1280,860";
/** How long the 6230 runs to its idle screen, ms of its own time, after a start (its operator network off). */
const TO_IDLE_MS = 45_000;
/** How long a delete of one file may take, ms of the phone's time. */
const DELETE_MS = 60_000;
/** The longest a step that waits for the machine waits on the wall, ms (the 6230's own DSP code in a browser). */
const WALL_MS = 30 * 60_000;

/** What the page says now, a page expression (JSON): the badge, the foot's words and what they wait for, the phone's
 *  state, whether it is on, its time, the files listed. */
const PAGE_NOW = `JSON.stringify((() => {
  const s = window.__ngfxe.state();
  const foot = document.querySelector("[data-files-saving]");
  return {
    badge: document.querySelector("[data-phone-state]")?.dataset.phoneState ?? null,
    foot: foot ? foot.textContent.replace(/\\s+/g, " ").trim() : null,
    doing: document.querySelector("[data-card-doing]")?.textContent ?? null,
    state: s.phone?.state ?? null,
    powered: s.phone?.powered ?? null,
    guest_s: Math.floor((s.phone?.guest_ms ?? 0) / 1000),
    rows: [...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label")).join(","),
    power: (s.log ?? []).filter((l) => /^(power|reset|watchdog|stop)/i.test(l)).slice(-3).join(" | "),
    queue: [...document.querySelectorAll("[data-install-panel] li[data-item]")]
      .map((l) => l.getAttribute("aria-label") + ":" + l.dataset.stage)
      .join(","),
  };
})())`;

/** The install queue's rows, a page expression (JSON): each one's title, stage and all its words, the heading it stands
 *  under (none for the one at the top), and whether it can be sent again. */
const QUEUE = `JSON.stringify([...document.querySelectorAll("[data-install-panel] li[data-item]")].map((l) => ({
  id: l.dataset.item,
  title: l.getAttribute("aria-label"),
  stage: l.dataset.stage,
  words: l.innerText.replace(/\\s+/g, " ").trim(),
  under: l.closest("[data-group]")?.dataset.group ?? null,
  again: !!l.querySelector("[data-send-again]"),
})))`;

/** How long a cancel may take to end, ms of the phone's time (the link stopped, the part sent deleted). */
const CANCEL_MS = 120_000;

export async function cardDeleteScene(h, { shots, mp3s, cancel = false }) {
  const { b, p, errors } = await h.page({ dsp: null, extra: [DESK] });
  const seen = { steps: [], timeline: [] };
  let n = 0;
  const shot = async (name) => {
    if (!shots) return null;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    n += 1;
    const file = `${String(n).padStart(2, "0")}-${name}.png`;
    writeFileSync(join(shots, file), Buffer.from(data, "base64"));
    return file;
  };
  // what the page says, each change with its wall time (s from the scene's start)
  const t0 = Date.now();
  let watching = true;
  const watched = (async () => {
    let last = "";
    while (watching) {
      const now = await p.eval(PAGE_NOW).catch(() => null);
      if (now !== null) {
        const o = JSON.parse(now);
        const key = JSON.stringify({ ...o, guest_s: undefined });
        if (key !== last) {
          seen.timeline.push({ at_s: Math.round((Date.now() - t0) / 100) / 10, ...o });
          last = key;
        }
      }
      await sleep(250);
    }
  })();
  const step = async (name, f) => {
    const t = Date.now();
    try {
      const r = (await f()) ?? {};
      seen.steps.push({ name, ok: true, s: Math.round((Date.now() - t) / 1000), ...r });
      return true;
    } catch (e) {
      const why = String(e?.message ?? e).slice(0, 6000);
      const file = await shot(`${name}-failed`).catch(() => null);
      seen.steps.push({ name, ok: false, s: Math.round((Date.now() - t) / 1000), why, shot: file });
      return false;
    }
  };
  /** The machine run `ms` of its own time from now. */
  const ran = async (ms) => {
    const from = (await state(p)).phone.guest_ms;
    await untilMachine(
      p,
      (s) => (s?.phone.open && s.phone.state === "running" && s.phone.guest_ms >= from + ms ? s : null),
      `${ms} ms of the phone's time`,
      { wall: WALL_MS },
    );
  };
  const filesRead = async (ms) => {
    const now = () => p.eval(`document.querySelector("[data-files-read]")?.dataset.filesRead ?? "not shown"`);
    await until(async () => ((await now()) === "ready" ? true : null), ms, "the phone's files read");
  };
  const toKinds = async () => {
    await menuSection(p, "files");
    for (
      let i = 0;
      i < 4 &&
      (await p.eval(
        `!document.querySelector('[data-files="kinds"]') && !!document.querySelector("[data-files-back]")`,
      ));
      i++
    ) {
      await clickSettled(p, "[data-files-back]", "");
      await sleep(400);
    }
    await filesRead(180000);
  };
  const toCard = async () => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="all"]', "");
    await sleep(500);
    await clickSettled(p, 'li[data-folder="Memory card"] [data-row]', "");
    await filesRead(30000);
    await sleep(500);
  };
  const rows = async () =>
    JSON.parse(
      await p.eval(
        `JSON.stringify([...document.querySelectorAll("li[data-file]")].map((l) => l.getAttribute("aria-label")))`,
      ),
    );
  /** The delete asked and answered: the files gone from the list, the foot back, the phone running and on. */
  const deleted = async (name, gone) => {
    await until(() => p.eval(`!!document.querySelector("[data-delete-ask]") || null`), 10000, "the delete's question");
    await sleep(400);
    await clickSettled(p, "[data-delete-ask] button", "Delete");
    const from = (await state(p)).phone.guest_ms;
    const said = [];
    const end = await untilMachine(
      p,
      async (s) => {
        const now = JSON.parse(await p.eval(PAGE_NOW));
        if (now.foot !== null && said.at(-1) !== now.foot) said.push(now.foot);
        if (s?.phone.state === "running" && s.phone.powered === false) return { off: now };
        if (now.foot === null && !now.rows.split(",").includes(gone)) return { done: now };
        return (s?.phone.guest_ms ?? 0) > from + DELETE_MS ? { late: now } : null;
      },
      `${name}: the delete's end`,
      { wall: WALL_MS },
    );
    const took_ms = (await state(p)).phone.guest_ms - from;
    await shot(name);
    if (end.off) {
      const { log, links } = await state(p);
      seen.log = log;
      seen.links = links;
      throw new Error(`the phone switched itself off: ${JSON.stringify({ said, now: end.off, log: log.slice(-12) })}`);
    }
    if (end.late)
      throw new Error(
        `not done ${DELETE_MS / 1000} s of the phone's time on: ${JSON.stringify({ said, now: end.late })}`,
      );
    // the phone runs on: its time moves and it stays on
    await ran(5000);
    const after = await state(p);
    if (!after.phone.powered) throw new Error("the phone is off after the delete");
    return { said, took_ms };
  };
  /** The MP3s `files` put on the card from its folder: asked, the phone off, the card written, the phone on again. */
  const onCard = async (files) => {
    await toCard();
    await p.setFiles("ngfxe_add", files);
    await until(() => p.eval(`!!document.querySelector("[data-card-add-ask]") || null`), 10000, "the question");
    await sleep(300);
    await clickSettled(p, "[data-card-add-go]", "");
    await until(() => p.eval(`!!document.querySelector("[data-card-doing]") || null`), 30000, "the change said");
    await until(() => p.eval(`!document.querySelector("[data-card-doing]") || null`), 600000, "the card changed");
    const names = files.map((f) => basename(f));
    await until(
      async () => ((await rows()).filter((r) => names.includes(r)).length === names.length ? true : null),
      300000,
      "the MP3s listed",
    );
  };
  /** The queue's rows now. */
  const queue = async () => JSON.parse(await p.eval(QUEUE));
  /** Waits, the machine running, until `f` of the queue's rows holds; fails if the phone switches itself off or
   *  `ms` of its time go by first. */
  const queueUntil = async (f, ms, what) => {
    const from = (await state(p)).phone.guest_ms;
    const end = await untilMachine(
      p,
      async (s) => {
        const q = await queue();
        if (s?.phone.state === "running" && s.phone.powered === false) return { off: q };
        if (f(q)) return { q };
        return (s?.phone.guest_ms ?? 0) > from + ms ? { late: q } : null;
      },
      what,
      { wall: WALL_MS },
    );
    if (end.off) throw new Error(`${what}: the phone switched itself off: ${JSON.stringify(end.off)}`);
    if (end.late) throw new Error(`${what}: not in ${ms / 1000} s of the phone's time: ${JSON.stringify(end.late)}`);
    return end.q;
  };
  /** The phone's music, as *Phone content* lists it. */
  const music = async () => {
    await toKinds();
    await clickSettled(p, '[data-files-kind="music"]', "");
    await filesRead(30000);
    await sleep(500);
    return rows();
  };
  /** The percentage in a row's words while it is sent. */
  const sent = (r) => (r?.stage === "sending" ? Number(/(\d+) %/.exec(r.words)?.[1] ?? -1) : -1);
  /** A row whose file was taken back says so, with the others that did not go, and can be sent again. */
  const saysCancelled = (r) => {
    if (r.under !== "Not sent" || !r.words.includes("Cancelled") || !r.again)
      throw new Error(`a cancelled row that doesn't say so: ${JSON.stringify(r)}`);
  };
  let image = null;
  try {
    await step("new-phone", async () => {
      await toModel(p, "RH-12");
      const before = (await state(p)).firmwareImages.map((i) => i.key);
      await p.setFiles("ngfxe_open", [h.die, join(h.die, "..", "final.nand")]);
      const s = await until(
        async () => {
          const s = await state(p);
          return s && !s.model.scanning && s.firmwareImages.some((i) => i.why === null && !before.includes(i.key))
            ? s
            : null;
        },
        300000,
        "the 6230's image among the firmware images",
      );
      image = s.firmwareImages.find((i) => i.why === null && !before.includes(i.key));
      await pressWhere(
        p,
        "li[data-image] button[data-start-new]",
        `el.closest("li").dataset.image === ${JSON.stringify(image.key)}`,
        "the image's Start",
        { taken: await imageStartTaken(p, image.key), lateMs: 120000 },
      );
      await newPhoneDialog(p, 120000);
      await create(p, "Card 6230", { dsp: null });
      await ran(TO_IDLE_MS);
      await shot("running");
    });
    if (cancel) {
      const [large, short] = mp3s.map((f) => basename(f));
      const row = (q, title) => q.find((r) => r.title === title);
      await step("cancelled-while-sent", async () => {
        await p.setFiles("ngfxe_install", mp3s);
        await queueUntil((q) => sent(row(q, large)) >= 2, 300000, "the large MP3 being sent");
        await shot("sending");
        const before = row(await queue(), large);
        await clickSettled(p, `[data-install-panel] li[data-item="${before.id}"] [data-cancel-item]`, "");
        const said = [];
        const q = await queueUntil(
          (q) => {
            const r = row(q, large);
            if (r && said.at(-1) !== r.words) said.push(r.words);
            return r?.stage === "cancelled";
          },
          CANCEL_MS,
          "the large MP3 cancelled",
        );
        await shot("cancelled");
        saysCancelled(row(q, large));
        return { before: before.words, said, after: row(q, large).words };
      });
      await step("queue-went-on", async () => {
        const q = await queueUntil(
          (q) => ["installed", "refused"].includes(row(q, short)?.stage),
          300000,
          "the short MP3's end",
        );
        await shot("went-on");
        if (row(q, short).stage !== "installed") throw new Error(`the short MP3: ${row(q, short).words}`);
        return { short: row(q, short).words };
      });
      await step("nothing-left", async () => {
        // the flash quiet: what the phone wrote is listed
        await ran(10000);
        const listed = await music();
        await shot("music");
        if (listed.includes(large)) throw new Error(`the large MP3 is still on the phone: ${listed.join(", ")}`);
        if (!listed.includes(short)) throw new Error(`the short MP3 is not on the phone: ${listed.join(", ")}`);
        if (!(await state(p)).phone.powered) throw new Error("the phone is off");
        return { listed };
      });
      await step("cancel-all", async () => {
        const had = (await queue()).map((r) => r.id);
        await p.setFiles("ngfxe_install", mp3s);
        // the new rows, once the queue shows them
        const ids = await until(
          async () => {
            const added = (await queue()).map((r) => r.id).filter((id) => !had.includes(id));
            return added.length === mp3s.length ? added : null;
          },
          30000,
          "the new rows",
        );
        await queueUntil(
          (q) => q.some((r) => ids.includes(r.id) && r.title === large && sent(r) >= 1),
          300000,
          "the large MP3 sent again",
        );
        // the short one only waits: off the list at once, the large one left alone
        await clickSettled(p, "[data-install-panel] [data-cancel-all]", "");
        const [large2] = (
          await queueUntil(
            (q) => q.filter((r) => ids.includes(r.id)).length === 1,
            30000,
            "the waiting one off the list",
          )
        ).filter((r) => ids.includes(r.id));
        if (large2.title !== large || large2.stage !== "sending")
          throw new Error(`Cancel all touched the one being sent: ${JSON.stringify(large2)}`);
        await clickSettled(p, `[data-install-panel] li[data-item="${large2.id}"] [data-cancel-item]`, "");
        const q = await queueUntil(
          (q) => q.filter((r) => ids.includes(r.id)).every((r) => r.stage === "cancelled"),
          CANCEL_MS,
          "the one being sent cancelled",
        );
        await shot("cancelled-all");
        q.filter((r) => ids.includes(r.id)).forEach(saysCancelled);
        await ran(10000);
        const listed = await music();
        if (listed.filter((r) => r === large).length > 0)
          throw new Error(`the large MP3 is on the phone: ${listed.join(", ")}`);
        if (!(await state(p)).phone.powered) throw new Error("the phone is off");
        return { rows: q.filter((r) => ids.includes(r.id)), listed };
      });
    } else {
      await deletes();
    }
  } finally {
    watching = false;
    await watched;
    seen.errors = errors.slice(-10);
    if (shots) writeFileSync(join(shots, cancel ? "cancel.json" : "delete.json"), JSON.stringify(seen, null, 2));
    await b.close();
  }
  return { ok: seen.steps.length === 5 && seen.steps.every((s) => s.ok), seen };

  /** The card's steps: the MP3s put on it, then deleted three ways. */
  async function deletes() {
    await step("mp3s-on-card", async () => {
      await onCard(mp3s);
      // the phone started again and settled at its idle screen
      await ran(TO_IDLE_MS);
      await shot("on-card");
      return { rows: await rows() };
    });
    const [first, second] = mp3s.map((f) => basename(f));
    await step("deleted-by-bin", async () => {
      await toCard();
      await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(first)}] [data-delete-file]`, "");
      return await deleted("deleted-by-bin", first);
    });
    await step("deleted-chosen", async () => {
      await toCard();
      // the phone's own menu open, a list in it, as a person may have left it: the keys go to the phone, not the panel
      await p.eval("document.activeElement?.blur()");
      for (const k of ["select", "down", "select"]) await pressPhone(p, k);
      await shot("menu-open");
      await clickSettled(p, `li[data-file][aria-label=${JSON.stringify(second)}] [data-slot="checkbox"]`, "");
      await sleep(300);
      await clickSettled(p, "[data-delete-chosen]", "");
      return await deleted("deleted-chosen", second);
    });
    await step("deleted-while-starting", async () => {
      await onCard([mp3s[0]]);
      // as soon as its row offers the bin (a file just put on the card is being written until the card has been quiet
      // for 7 s of the phone's time), the phone still starting: far from its idle screen
      const bin = `li[data-file][aria-label=${JSON.stringify(first)}] [data-delete-file]`;
      await untilMachine(
        p,
        async () => ((await p.eval(`!!document.querySelector(${JSON.stringify(bin)})`)) ? true : null),
        "the row's bin",
        { wall: WALL_MS },
      );
      const at_ms = (await state(p)).phone.guest_ms;
      if (at_ms >= TO_IDLE_MS / 2) throw new Error(`the phone ran ${at_ms} ms before the bin was offered`);
      await shot("while-starting");
      await clickSettled(p, bin, "");
      return { at_ms, ...(await deleted("deleted-while-starting", first)) };
    });
  }
}
