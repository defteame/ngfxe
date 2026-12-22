// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `media-switch` scene (run with its runner's helpers): the camera and microphone changed in Status while the
// phone runs.

import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  choose,
  guestMs,
  guestWait,
  key,
  menuAway,
  menuSection,
  powerOn,
  pressPhone,
  screen,
  state,
  takesSettingsNote,
  untilMachine,
} from "./drive.mjs";
/** A picture of one colour, `w × h`, as a binary PPM (P6): what the camera's picker takes in (`.ppm`). */
function plainPpm(w, h, [r, g, b]) {
  const head = Buffer.from(`P6\n${w} ${h}\n255\n`, "ascii");
  const body = Buffer.alloc(w * h * 3);
  for (let i = 0; i < w * h; i++) body.set([r, g, b], i * 3);
  return Buffer.concat([head, body]);
}

/** The camera and microphone changed in Status while the phone runs (--die: the RH-20 04.08 die), as a person changes
 *  them: the test card, a picture file (plain green, through the page's picker) and the test card again, each in front
 *  of the lens at once (the core's preview and the phone's viewfinder show it; nothing waits for a restart). Then, in a
 *  call to the echo test: the test sound heard (the level of what the phone hears), this device's microphone (Chrome's
 *  fake one, the origin granted) taken at once and heard, and the test sound again, the device let go. `--shots DIR`
 *  keeps Status's group at each step (`status-media-*.png`); `--viewport phone` runs on a phone's screen and keeps
 *  Status's group alone, as it opens and with the test card chosen. */
export async function mediaSwitch(h) {
  const { opt, page, importDie, stillScreen, answerSettings, steps, url, FAKE_DEVICES, TO_VIEWFINDER } = h;
  const shots = opt("--shots");
  const phone = opt("--viewport") === "phone";
  const { b, p, errors } = await page({
    extra: shots && !phone ? [FAKE_DEVICES, "--window-size=1440,900"] : [FAKE_DEVICES],
    viewport: phone ? { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } : null,
  });
  const at = phone ? "phone-" : "";
  const keep = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    await p.eval(`document.querySelector('[data-menu-group="media"]')?.scrollIntoView({ block: "start" })`);
    await sleep(300);
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `status-media-${at}${name}.png`), Buffer.from(data, "base64"));
  };
  const live = async () => (await state(p))?.live ?? null;
  const stats = async () => (await state(p))?.core?.stats ?? {};
  const lcd = async () =>
    createHash("sha256")
      .update(await screen(p))
      .digest("hex")
      .slice(0, 16);
  /** A choice made in Status's camera and microphone (opened for it), then the keys back to the phone: the menu put
   *  away where it is a sheet over the page, the phone focused. */
  const inStatus = async (name, value) => {
    await menuSection(p, "status");
    await choose(p, name, value);
  };
  const toPhone = async () => {
    await menuAway(p);
    await p.eval(`document.querySelector("[data-phone-keys]")?.focus({ preventScroll: true })`);
  };
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-e2e-picture-"));
  const picture = join(dir, "green.ppm");
  writeFileSync(picture, plainPpm(64, 48, [0, 200, 0]));
  try {
    const origin = new URL(url).origin;
    for (const name of ["camera", "microphone"]) {
      await b.cdp.send("Browser.setPermission", { permission: { name }, setting: "granted", origin });
    }
    const row = await importDie(p);
    await powerOn(p, steps);
    const idle = await stillScreen(p, 3000, 300000);
    // the operator's settings note answered first: it comes 15 s after the phone registers, which it does for the call
    // below, and would take the walk's keys
    if (!phone) await answerSettings(p, { idle, note: takesSettingsNote(row.image.product) });
    await menuSection(p, "status");
    const group = await until(
      () => p.eval(`!!document.querySelector('[data-menu-group="media"] select[name="camera-input"]') || null`),
      10000,
      "Status's camera and microphone",
    );
    await keep("opened");
    await choose(p, "camera-input", "pattern");
    const card = await until(
      async () => {
        const l = await live();
        return l?.media?.camera === "pattern" && (await stats()).camera_own === "pattern" && l.preview?.spread > 100
          ? l.preview
          : null;
      },
      30000,
      "the test card in front of the lens",
    );
    await keep("test-card");
    if (phone) return { ok: !!group && !!card && errors.length === 0, viewport: "phone", card, errors };
    // the phone's own viewfinder on it
    await toPhone();
    for (const k of TO_VIEWFINDER) await pressPhone(p, k);
    await guestWait(p, await guestMs(p), 3000);
    const screenCard = await lcd();
    // a picture file through the page's picker: the camera's at once
    await inStatus("camera-input", "file");
    await p.setFiles("ngfxe_camera", [picture]);
    const green = await untilMachine(
      p,
      async (s) => {
        const pv = s?.live.preview;
        return s?.live.media?.camera === "file" &&
          (await stats()).camera_own === "file" &&
          pv &&
          pv.spread < 40 &&
          pv.mean[1] > 150 &&
          pv.mean[0] < 60
          ? { preview: pv, file: s.live.media.camera_file }
          : null;
      },
      "the picture in front of the lens",
      { guest: 30000 },
    );
    await guestWait(p, await guestMs(p), 2000);
    const screenPicture = await lcd();
    await keep("picture");
    // the test card again
    await inStatus("camera-input", "pattern");
    const again = await untilMachine(
      p,
      async (s) => (s?.live.preview?.spread > 100 && (await stats()).camera_own === "pattern" ? s.live.preview : null),
      "the test card again",
      { guest: 30000 },
    );
    await guestWait(p, await guestMs(p), 2000);
    const screenAgain = await lcd();
    const waitedCamera = (await live())?.media?.waiting ?? null;
    await toPhone();
    await pressPhone(p, "end");
    await pressPhone(p, "end");
    // the microphone: the test sound (a new phone's default here), at once
    await inStatus("mic-input", "builtin");
    const testSound = await until(
      async () => ((await live())?.media?.mic_file === "" ? true : null),
      5000,
      "the test sound",
    );
    // a call to the echo test: the phone listens
    await toPhone();
    for (const k of ["5", "5", "5", "0", "1", "0", "0"]) await pressPhone(p, k);
    await key(p, { code: "F3", key: "F3", windowsVirtualKeyCode: 114 }, true);
    await guestWait(p, await guestMs(p), 300);
    await key(p, { code: "F3", key: "F3", windowsVirtualKeyCode: 114 }, false);
    /** The loudest level the status says over `ms` of the machine's time. */
    const loudest = async (ms) => {
      let top = 0;
      const until0 = (await guestMs(p)) + ms;
      while ((await guestMs(p)) < until0) {
        top = Math.max(top, (await live())?.mic_level ?? 0);
        await sleep(100);
      }
      return top;
    };
    await untilMachine(p, async (s) => (s?.phone.call === "active" ? true : null), "the call connected", {
      guest: 60000,
    });
    const levelTest = await loudest(4000);
    await keep("call-test-sound");
    // this device's microphone: asked for (the origin granted), taken at once, heard
    await inStatus("mic-input", "ask");
    const device = await untilMachine(
      p,
      async (s) =>
        s?.live.asks.mic.state === "live" && s.live.status?.mic != null && (await stats()).live_samples >= 8000
          ? { mic: s.live.status.mic }
          : null,
      "this device's microphone in the call",
      { guest: 60000 },
    );
    const levelDevice = await loudest(4000);
    await keep("call-device");
    // the test sound again: the device let go
    await inStatus("mic-input", "builtin");
    const letGo = await untilMachine(
      p,
      async (s) => (s?.live.status?.mic == null && s?.live.media?.mic_file === "" ? true : null),
      "this device's microphone let go",
      { guest: 30000 },
    );
    const levelAgain = await loudest(3000);
    const waitedMic = (await live())?.media?.waiting ?? null;
    await toPhone();
    await pressPhone(p, "end");
    return {
      ok:
        !!group &&
        !!card &&
        !!green &&
        !!again &&
        screenPicture !== screenCard &&
        screenAgain !== screenPicture &&
        JSON.stringify(waitedCamera) === "[]" &&
        !!testSound &&
        levelTest > 0 &&
        !!device &&
        levelDevice > 0 &&
        !!letGo &&
        levelAgain > 0 &&
        JSON.stringify(waitedMic) === "[]" &&
        errors.length === 0,
      card,
      picture: green,
      again,
      screens: { card: screenCard, picture: screenPicture, again: screenAgain },
      waited: { camera: waitedCamera, mic: waitedMic },
      levels: { test_sound: levelTest, device: levelDevice, again: levelAgain },
      device,
      errors,
    };
  } finally {
    await b.close();
    rmSync(dir, { recursive: true, force: true });
  }
}
