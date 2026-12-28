// SPDX-License-Identifier: MPL-2.0
// What the store asks of the page (`Deps`), the real ones: downloads, the audio context (`./audio.ts`), the file
// pickers, the clock, stored preferences (missing or refused storage only loses the preference), this device's cameras
// and microphones (`getUserMedia`, secure pages only), what this device can feel (`../core/haptics.ts`) and what
// changes the list of phones outside this tab (`./libraryWatch.ts`). Also the test drivers' hooks (`window.__ngfxe`).

import type { CameraPreview, Core, DspMode, Face, VibraHeard } from "../core/types";
import { createPickers } from "../core/files";
import { foldersGone } from "../core/folders";
import { base64OfBytes } from "@ngfxe/core";
import { saveDownload } from "@ngfxe/host-web/download";
import { renderBuzz } from "../core/buzz";
import { pageHaptics, type Haptics } from "../core/haptics";
import { whyNot } from "../model/library/families";
import type { Hit, Scene } from "../model/skin/scene";
import { shownScene } from "../features/phone/stage/SceneView";
import { editorText } from "../features/skin-editor/textHook";
import { stageHitAt } from "../features/phone/stage/stageHit";
import { fingerKeyAt } from "../features/phone/PhoneUi";
import { sizeText } from "../model/skin/size";
import { boxOf } from "../model/skin/touch";
import { shownPose } from "../model/skin/views";
import { stateName } from "../model/status/status";
import { stageWords } from "../model/content/says";
import { markUnasked } from "../model/options/mediaWhere";
import type { LiveKind, MediaDeps } from "../store/state";
import { panelOf, type AppState, type AppStore, type Deps } from "../store/store";
import { browserAudioHost, pageSound, type PageSound } from "./audio";
import { libraryWatch } from "./libraryWatch";
import { browserAudioSession, micSession, type MicSession } from "./micSession";
import { onThemeChange, runningStageRule } from "./stageRule";
import { diag, diagNow } from "../shared/lib/diag";
import { pageStorage } from "@ngfxe/ui-kit/storage";
import { boxOf as boxOnPage } from "@ngfxe/ui-kit/frame";

/** What is asked of a camera when none is chosen: the back one, as a phone's or a tablet's own camera app opens it (left
 *  to itself, the browser gives the front one). Ideal, never exact: a computer's cameras face no way it knows of, and it
 *  gives its default one. */
const BACK: MediaTrackConstraints = { facingMode: { ideal: "environment" } };

/** This computer's cameras and microphones through the browser; none on a page that is not secure. `session` hears of
 *  each microphone (none: the browser has no audio session to tell). */
export function media(session?: MicSession): MediaDeps | undefined {
  const md = (navigator as { mediaDevices?: MediaDevices }).mediaDevices;
  if (!md?.getUserMedia) return undefined;
  const ask = (kind: LiveKind, id?: string): MediaStreamConstraints => {
    const deviceId = id === undefined || id === "" ? undefined : { exact: id };
    // the phone's own sound path is the one that counts: the browser's echo, noise and gain processing off
    return kind === "camera"
      ? { video: deviceId ? { deviceId } : BACK }
      : {
          audio: {
            echoCancellation: false,
            noiseSuppression: false,
            autoGainControl: false,
            ...(deviceId ? { deviceId } : {}),
          },
        };
  };
  /** The browser asked for a kind, the audio session told of a microphone before and of the answer. */
  const get = (kind: LiveKind, id?: string): Promise<MediaStream> => {
    const s = kind === "mic" ? session : undefined;
    s?.asking();
    return md.getUserMedia(ask(kind, id)).then(
      (stream) => {
        s?.answered(stream);
        return stream;
      },
      (e: unknown) => {
        s?.answered(null);
        throw e;
      },
    );
  };
  return {
    async devices(kind) {
      // the permission first: a device's label exists only once the page is allowed; the stream is let go at once
      const probe = await get(kind);
      // the camera it opened, read while it is open: phones usually list the front one first
      const given = kind === "camera" ? probe.getVideoTracks()[0]?.getSettings().deviceId : undefined;
      for (const t of probe.getTracks()) t.stop();
      if (kind === "mic") session?.stopped();
      const want = kind === "camera" ? "videoinput" : "audioinput";
      const word = kind === "camera" ? "Camera" : "Microphone";
      return (await md.enumerateDevices())
        .filter((d) => d.kind === want)
        .map((d, i) => ({
          id: d.deviceId,
          label: d.label === "" ? `${word} ${i + 1}` : d.label,
          given: d.deviceId === given,
        }));
    },
    open: (kind, id) => {
      // asked at once (inside the person's tap); a refusal that comes at once, the page never left for a prompt, is
      // the browser's own without asking (another app on iOS with its camera off in iOS Settings, or the site's)
      const t0 = performance.now();
      let away = false;
      const left = () => {
        away = true;
      };
      window.addEventListener("blur", left);
      document.addEventListener("visibilitychange", left);
      const done = () => {
        window.removeEventListener("blur", left);
        document.removeEventListener("visibilitychange", left);
      };
      return get(kind, id).then(
        (s) => {
          done();
          return s;
        },
        (e: unknown) => {
          done();
          throw markUnasked(e, performance.now() - t0, away);
        },
      );
    },
    stopped(kind) {
      if (kind === "mic") session?.stopped();
    },
    async permission(kind) {
      // a browser that does not name the camera's permission to the page (Firefox) says nothing: the page asks
      const p = (navigator as { permissions?: Permissions }).permissions;
      if (!p) return "unknown";
      try {
        return (await p.query({ name: kind === "camera" ? "camera" : "microphone" })).state;
      } catch {
        return "unknown";
      }
    },
  };
}

/** How long a hidden page — no animation frames — waits to run what waits for the next frame, milliseconds. */
const FRAME_LATE_MS = 250;

/** Runs `f` once at the next animation frame, or after `FRAME_LATE_MS` where none comes (a hidden page, a minimised
 *  window): the session's log taken in once a frame. */
function nextFrame(f: () => void): void {
  let done = false;
  const run = () => {
    if (done) return;
    done = true;
    clearTimeout(late);
    f();
  };
  const late = setTimeout(run, FRAME_LATE_MS);
  requestAnimationFrame(run);
}

/** The page's sound (`./audio.ts`) while its deps live: the test drivers read it. */
let sound: PageSound | null = null;

/** The output latency hint for the page's next AudioContext, seconds; null for the browser's interactive latency. Set
 *  only by the test drivers (`window.__ngfxe.audioLatency`) to measure with the queue off: a larger output buffer
 *  standing in for a phone's. */
let latencyForTests: number | null = null;

/** The page's deps; `store` is asked for lazily (the pickers hand it their files). */
export function pageDeps(store: () => AppStore): Deps & { dispose(): void } {
  const own = pageSound(browserAudioHost(() => latencyForTests));
  sound = own;
  /** The theme's observers the store asked for (`Deps.onTheme`), stopped with the page. */
  const themeWatches: (() => void)[] = [];
  const pickers = createPickers(
    document,
    (files, purpose) => {
      store().getState().importFiles(files, purpose);
    },
    (files) => {
      store().getState().installFiles(files);
    },
  );
  // where the browser has an audio session, the microphone's way in and out of it
  const session = browserAudioSession();
  const cams = media(session && micSession(session, (turn) => own.rest(turn)));
  // the buzz is part of the phone's sound: in the page's current context (none before the first is made), through the
  // phone's own output
  let heard: AudioContext | null = null;
  own.listen((c) => {
    heard = c;
  });
  const haptics = pageHaptics(
    () => heard,
    undefined,
    (c) => own.output(c as AudioContext),
  );
  const library = libraryWatch(window);
  return {
    save(d) {
      saveDownload(d.name, d.blob);
    },
    audio: () => own.context(),
    onAudio(f) {
      own.listen(f);
    },
    audioOutput: (c) => own.output(c),
    playSound: (wav) => own.play(wav),
    pick(what) {
      pickers.pick(what);
    },
    now: () => Date.now(),
    stageRule: () => runningStageRule(),
    onTheme: (f) => {
      themeWatches.push(onThemeChange(document, f));
    },
    frame: nextFrame,
    prefs: pageStorage,
    ...(cams ? { media: cams } : {}),
    haptics,
    library,
    foldersGone: (keys) => foldersGone(keys),
    dispose() {
      for (const stop of themeWatches) stop();
      library.dispose();
      haptics.dispose();
      pickers.dispose();
      own.dispose();
      if (sound === own) sound = null;
    },
  };
}

/** A camera preview in figures (`testState`): its size, its pixels' mean colour, and their spread, the largest gap of
 *  any channel between its brightest and darkest pixel (wide for a test card's bars, none for a plain picture). */
function previewFigures(pv: CameraPreview): { size: string; mean: number[]; spread: number } {
  const raw = atob(pv.rgb);
  const sum = [0, 0, 0];
  const lo = [255, 255, 255];
  const hi = [0, 0, 0];
  const n = Math.floor(raw.length / 3);
  for (let i = 0; i < n; i++) {
    for (let c = 0; c < 3; c++) {
      const v = raw.charCodeAt(i * 3 + c);
      sum[c] = (sum[c] ?? 0) + v;
      lo[c] = Math.min(lo[c] ?? 255, v);
      hi[c] = Math.max(hi[c] ?? 0, v);
    }
  }
  return {
    size: `${pv.width}x${pv.height}`,
    mean: sum.map((v) => Math.round(v / Math.max(1, n))),
    spread: Math.max(...hi.map((v, c) => v - (lo[c] ?? 0))),
  };
}

/** Whether the phone of a flash image has a memory card's slot, by the image's `face`; null where the core has none for
 *  it (an image it cannot read, as another family's before that family's module runs). */
const slotOfImage = (face: Face | null | undefined): boolean | null => (face ? face.card_slot === true : null);

/** The page's state as the test drivers read it (JSON-able). */
export function testState(s: AppState, core: Core): unknown {
  const p = s.phone;
  return {
    phase: s.phase,
    startError: s.startError,
    // a closed phone's files still being written (a page reloaded meanwhile would lose them)
    closing: s.closing,
    // the phone instance being deleted after Stop's *Stop and delete this phone instance*: its key, until the core
    // answers
    removing: s.removing,
    // the phone whose Start was pressed, until it opens: its key
    starting: s.starting?.key ?? null,
    storage: s.info?.storage ?? null,
    // what the core's host can do (the desktop's smoke test reads it)
    capabilities: s.info?.capabilities ?? [],
    message: s.message,
    report: s.report,
    dialog: s.dialog,
    // the phone's stage, as chosen
    stage: s.stage,
    // the immersive view as the person set it (null: the device's default)
    immersive: s.immersive,
    // the library's listing (its phones and firmware images are `phones` and `firmwareImages` below)
    model: {
      scanning: s.scanning,
      sources: s.library?.sources ?? "",
      selected: s.selected,
    },
    phone: p
      ? {
          open: true,
          key: p.key,
          // which opening of a phone this is (new at each start and restart), for waits on one session
          session: p.session,
          state: stateName(p.state),
          folder: p.folder,
          names: p.face.names,
          // how its navigation key moves (the rock scene's)
          nav: p.face.nav ?? null,
          powered: p.status.powered,
          // whether its telephone is on, where its power key switches that alone
          telephone: p.status.telephone ?? null,
          // the lights the stage answers
          display_light: p.status.display_light,
          keypad_light: p.status.keypad_light,
          keys_down: p.status.keys_down,
          steps: p.status.steps,
          guest_ms: p.status.guest_ms,
          speed_pct: p.status.speed_pct,
          // the network and the call as the status has them
          net: p.status.net,
          call: p.status.call,
          // the vibra's motor (the haptics scene's)
          vibra: p.status.vibra,
          paused: p.status.paused,
          // the battery as the machine has it
          battery_cell: p.status.battery_cell,
          fast: p.status.fast,
          scale: p.scale,
          fit: p.size === "fit",
          // the size chosen (`fit`, `real`, `N`, `N+`: above the fit) and what the view measured
          size: sizeText(p.size),
          measure: p.measure,
          photo: p.photo,
          look: p.options.look,
          skin: p.options.skin,
          // the views its options tick (the shown ones are `scene()`'s items)
          views: p.options.views,
          // the pose it is shown in, by its id (null: a phone of one pose)
          pose: p.face.poses.length > 0 ? (p.face.poses[shownPose(p)]?.id ?? null) : null,
          // what is in each connector (the face's order), and the identified accessory its options keep
          attached: p.status.attached,
          pop_port: p.options.pop_port,
        }
      : { open: false },
    notice: s.notice,
    keys: s.keyLog,
    downloads: s.downloads,
    log: p?.log.slice(-40) ?? [],
    // the host links' own lines (as the session prints them: `FBUS client 127.0.0.1:N connected at step N`, `IR   client gone at step N`)
    links: p?.links ?? [],
    keymap: s.keymap ? { errors: s.keymap.errors, bound: s.keymap.bound } : null,
    // where the app is (Home, a model's page, a new phone's), the phones and firmware images, each phone's snapshots,
    // what waits for the running phone's restart, the builds
    route: s.route,
    // *Try it* under way, or ended without its phone: its id and stage (null: none)
    tryIt: s.tryIt,
    phones: (s.library?.phones ?? []).map((p) => ({
      key: p.key,
      name: p.name,
      model: p.model,
      product: p.product,
      board: p.board,
      revision: p.revision,
      firmware: p.firmware,
      image: p.image,
      lle: p.lle,
      memory: p.memory,
      snapshots: p.snapshots,
      started: p.started,
      why: whyNot(p, s),
      // where its memory came from, as its panel says (`unknown (imported from …)`: an imported phone folder)
      source: panelOf(s.library, p.key)?.rows.find(([label]) => label === "Source")?.[1] ?? null,
      // its memory card's slot, as the core lists it: the card in it, none where it is empty (null: no slot)
      card_slot: p.card_slot ?? null,
    })),
    firmwareImages: (s.library?.images ?? []).map((i) => ({
      key: i.key,
      model: i.model,
      product: i.product,
      board: i.board,
      revision: i.revision,
      firmware: i.firmware,
      build: i.build,
      source: i.source,
      used_by: i.used_by,
      why: whyNot(i, s),
      variant: i.variant ?? null,
      // whether its phone has a memory card's slot (null: not known, the core running another family's module)
      card_slot: slotOfImage(panelOf(s.library, i.key)?.face),
    })),
    flow: {
      product: s.flow.product,
      board: s.flow.board,
      image: s.flow.image,
      name: s.flow.name,
      error: s.flow.error,
      // the new phone's dialog open (a firmware image's Start)
      configuring: s.flow.configuring,
      busy: s.flow.busy,
    },
    snapshotsOf: s.snapshotsOf,
    pending: s.pending,
    builds: s.builds,
    // what each build was given: a product file with its installer, or the installer alone
    builtFrom: s.builtFrom,
    // the variants each build offers, the chosen ones and those built
    variants: Object.fromEntries(
      Object.entries(s.variants).map(([b, v]) => [
        b,
        v.loading
          ? null
          : v.entries.map((e) => ({ slug: e.slug, reference: e.reference, kind: e.kind ?? "standard", die: e.die })),
      ]),
    ),
    chosenVariant: s.chosenVariant,
    builtVariant: s.builtVariant,
    // the files given, and the rows of the versions no build registers they name (each its card's)
    offered: s.offered.map((f) => ({
      name: f.name,
      role: f.role,
      builds: f.builds,
      ...(f.unlisted
        ? {
            unlisted: f.unlisted.map((m) => ({
              product: m.product,
              builds: m.builds.map((b) => ({
                build: b.build,
                trial: b.trial ?? null,
                dies: b.dies.map((d) => ({ id: d.id, product_file: d.product_file })),
              })),
            })),
          }
        : {}),
    })),
    // the firmware this ngfxe runs and builds, once Home asked: each model's builds, their boards and dies (each die's
    // id, and whether a product file lays it)
    support:
      s.support?.models.map((m) => ({
        product: m.product,
        boards: m.revisions.filter((r) => r.runs).map((r) => r.board),
        builds: m.builds.map((b) => ({
          build: b.build,
          boards: b.boards,
          dies: b.dies.map((d) => ({ id: d.id, product_file: d.product_file })),
        })),
      })) ?? null,
    draft: s.draft,
    // this computer's camera and microphone: the choices, the browser's answers, what the phone has
    live: {
      camera: { ...s.live.camera, devices: s.live.camera.devices.length },
      mic: { ...s.live.mic, devices: s.live.mic.devices.length },
      status: p ? { camera: p.status.live_camera, mic: p.status.live_mic } : null,
      // asked for when the phone uses them: each kind's ask, and the phone's use as its status says it
      asks: s.asks,
      in_use: p ? { camera: p.status.camera_in_use, mic: p.status.mic_in_use } : null,
      // set while it runs (Status's camera and microphone): the sources, what waits for a restart, the core's camera
      // preview in figures (`previewFigures`) and the loudest sample the phone heard since the last status
      media: p
        ? {
            camera: p.options.camera,
            camera_file: p.options.camera_file,
            mic_file: p.options.mic_file,
            camera_access: p.options.camera_access,
            mic_access: p.options.mic_access,
            waiting: Object.keys(s.pending.options),
          }
        : null,
      preview: s.preview ? previewFigures(s.preview) : null,
      mic_level: p?.status.mic_level ?? 0,
    },
    // the install queue: each item's title, route and stage, in words as the panel says them
    content: {
      available: s.content.available,
      open: s.content.open,
      phone: s.content.view?.phone ?? null,
      items: (s.content.view?.items ?? []).map((i) => ({
        id: i.id,
        title: i.title,
        kind: i.kind,
        route: i.route === null ? null : (i.routes[i.route]?.words ?? null),
        stage: i.stage.stage,
        words: stageWords(i),
      })),
    },
    // the pre-built flash images: the section, its rows, each download as it last stood; the desktop's registry
    // switched off and the banner that offers it
    images: {
      shown: s.images.shown,
      off: s.images.catalog?.off === true,
      banner: s.images.catalog?.banner === true,
      loading: s.images.loading,
      error: s.images.error,
      summary: s.images.catalog?.summary ?? null,
      // each row with its model (New phone offers a model's rows, by revision)
      rows: (s.images.catalog?.groups ?? []).flatMap((g) =>
        g.rows.map((r) => ({
          id: r.id,
          action: r.action,
          key: r.key,
          state: r.state,
          product: g.product,
          board: r.board,
        })),
      ),
      transfers: s.images.transfers,
    },
    // the DSP the phones run with, LLE mode's sounds kept whole, the page's title, what a Power on asks or waits for
    dsp: s.dsp,
    dspBusy: s.dspBusy,
    sounds: s.sounds.map((t) => ({ name: t.name, seconds: t.seconds, saved: t.saved })),
    title: document.title,
    keptAsk: s.keptAsk,
    heldAsk: s.heldAsk,
    waiting: s.waiting,
    keptBehaviours: s.library?.kept_behaviours ?? [],
    // the page's sound: its context's state, held back or not, the contexts made and replaced (`./audio.ts`)
    sound: sound?.debug() ?? null,
    // the internet through this computer: what the host cannot do now, and what it fetched for the phone (the host's
    // capabilities: above)
    unavailable: s.info?.unavailable ?? [],
    internet: p ? p.status.internet : null,
    // the way to the site's gateway as the web core said it (null: nothing said)
    gateway: s.gateway,
    core: core.debugState(),
    // what the page kept of its recent doings for a diagnosis (`../shared/lib/diag.ts`), each with the page's clock: an
    // imported skin's pictures asked and what came of each, the photo loaded or given up, the notices shown, how each
    // Save of a phone's options ended
    diag: {
      now: diagNow(),
      skin_asks: diag.skinAsks.list(),
      photo: diag.photo.list(),
      notices: diag.notices.list(),
      saves: diag.saves.list(),
    },
  };
}

/** The scene the phone view shows, where its box is on the page, and the skin it is of: for `window.__ngfxe.scene()`
 *  (null while no phone is shown). */
function sceneForTests(): { origin: [number, number]; skin: string | null; scene: Scene } | null {
  const s = shownScene();
  const at = boxOnPage(document.querySelector("[data-phone-keys]"));
  if (!s || !at) return null;
  const skin = s.presenter.skin;
  return {
    origin: [at.left, at.top],
    skin: skin ? (skin.package === "" ? skin.id : `${skin.package}/${skin.id}`) : null,
    scene: s.scene,
  };
}

/** The moves of the scene shown (`window.__ngfxe.moves()`): each the pose it leads to (its id) and the middle of its
 *  outline's box on the page, client pixels, where a scene clicks to change the pose. None where no phone is shown. */
function movesForTests(): { to: string; x: number; y: number }[] {
  const s = sceneForTests();
  const phone = shownScene()?.presenter.face;
  if (!s || !phone) return [];
  return s.scene.items.flatMap((item) =>
    item.places.flatMap((p) => {
      if (!("move" in p)) return [];
      const b = boxOf(p.shape);
      return [{ to: phone.poses[p.move]?.id ?? "", x: s.origin[0] + b.x + b.w / 2, y: s.origin[1] + b.y + b.h / 2 }];
    }),
  );
}

/** The key a finger at a point of the page presses (client pixels; `contact` its half size, CSS pixels) by the phone
 *  view's touch areas (`window.__ngfxe.touch(x, y, contact)`); null: none, or no phone shown. */
function touchForTests(x: number, y: number, contact = 0): number | null {
  return fingerKeyAt(x, y, contact);
}

/** What the presenter shown finds at a point of the page, client pixels (`window.__ngfxe.hit(x, y)`). */
function hitForTests(x: number, y: number): Hit | null {
  const s = shownScene();
  const stage = document.querySelector("[data-phone-keys]");
  // the stage's own hit test: what the immersive view's tap on the ground asks too
  return s && stage ? stageHitAt(s.presenter, s.scene, stage, x, y) : null;
}

/** A WAV file's bytes, base64: 16-bit mono `pcm` at `rate`. */
function wavBase64(pcm: Int16Array, rate: number): string {
  const head = new DataView(new ArrayBuffer(44));
  const text = (at: number, t: string) => {
    for (let i = 0; i < t.length; i++) head.setUint8(at + i, t.charCodeAt(i));
  };
  text(0, "RIFF");
  head.setUint32(4, 36 + pcm.byteLength, true);
  text(8, "WAVEfmt ");
  head.setUint32(16, 16, true);
  head.setUint16(20, 1, true);
  head.setUint16(22, 1, true);
  head.setUint32(24, rate, true);
  head.setUint32(28, rate * 2, true);
  head.setUint16(32, 2, true);
  head.setUint16(34, 16, true);
  text(36, "data");
  head.setUint32(40, pcm.byteLength, true);
  const file = new Uint8Array(head.byteLength + pcm.byteLength);
  file.set(new Uint8Array(head.buffer));
  file.set(new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength), head.byteLength);
  return base64OfBytes(file);
}

/** How many of the vibra's heard states the test hooks keep (`heard()`). */
const HEARD_KEPT = 64;

/** How many changes of the phone's vibra and sound the test hooks keep (`edges()`): room for a tune whose every note
 *  switches its sound. */
const EDGES_KEPT = 1024;

/** A change of the phone's vibra or sound (anything audible on its mixer) as its status said it (`first`: the state the
 *  phone came with): the machine's time, the page's clock when the status arrived, and the core's last pacing report
 *  (the longest gap between two slices, the pacer's re-anchors and the sink's underruns so far). */
interface Edge {
  what: "vibra" | "sound";
  on: boolean;
  first: boolean;
  guest_ms: number;
  at: number;
  gap_max_us: number | null;
  reanchors: number | null;
  underruns: number | null;
}

/** The core's pacing figures in its debug state (`Core.debugState`'s `stats.driver`), where it reports them. */
function pacing(state: unknown): Pick<Edge, "gap_max_us" | "reanchors" | "underruns"> {
  const d = (
    state as {
      stats?: { driver?: { gap_max_us?: number; reanchors?: number; audio?: { underrun_events?: number } } };
    } | null
  )?.stats?.driver;
  return {
    gap_max_us: d?.gap_max_us ?? null,
    reanchors: d?.reanchors ?? null,
    underruns: d?.audio?.underrun_events ?? null,
  };
}

/** `window.__ngfxe`, the test drivers' hooks:
 *
 *  - `state()`: the page's state, read-only (`testState`).
 *  - `probe(request, image, more)`: a measurement in the core's worker (the boot in Chrome, `bench --browser`).
 *  - `hash(path)`: a stored file's SHA-256 (a kept flash image checked through a reload). `probe` and `hash` reject
 *    where the core runs no machine.
 *  - `scene()`, `hit(x, y)`: the phone's scene as its presenter laid it out, and what the presenter finds at a point of
 *    the page (the contract held to the browser's own layout and hit test).
 *  - `touch(x, y, contact)`: the key a finger there presses.
 *  - `runFor(ms)`: runs the running phone `ms` of its own time, then stops it (`0`: stops it now), so a key is held for
 *    the machine's time however slowly the host runs.
 *  - `make(image, name, dsp)`: makes a phone of firmware image `image` with a new phone's options, named `name` (else
 *    as a new phone is), on DSP `dsp` where its build offers it (else a new phone's, LLE), not started; for a scene
 *    whose setup needs one (scenes that test making a phone use the page's buttons). Its key, or null.
 *  - `haptics()`: what the device feels and what follows the vibra now (none on a page without them).
 *  - `buzz(seconds, edges)`: the vibra's buzz alone as a WAV file (base64), rendered offline with the vibra switched at
 *    `edges` (seconds).
 *  - `heard()`: the latest `HEARD_KEPT` vibra states as its sound carried them (the core's `onVibraHeard`: each `{ on,
 *    at }`, `at` on `performance.now()`'s clock; null where the sound stopped carrying it).
 *  - `edges()`: the latest `EDGES_KEPT` changes of the vibra and the sound, from every status the page had (`Edge`).
 *  - `transfers()`: each image download's largest `done` and `resumed` since it began, by its id, from every change of
 *    its transfer.
 *  - `audioLatency(seconds)`: the output latency hint for the page's next AudioContext (`latencyForTests`). */
export function installTestHooks(store: AppStore, core: Core, haptics?: Haptics): void {
  // eslint-disable-next-line no-restricted-syntax -- the drivers' hook answers a driver, in the core's words: no person reads it (eslint.config.js)
  const none = () => Promise.reject(new Error("this core runs no machine: no probe"));
  const probe: NonNullable<Core["probe"]> = (request, image, more) =>
    core.probe ? core.probe(request, image, more) : none();
  const hash: NonNullable<Core["hash"]> = (path) => (core.hash ? core.hash(path) : none());
  // the phone's vibra as its sound was heard (the core's `onVibraHeard`), its latest states
  const heard: (VibraHeard | null)[] = [];
  core.onVibraHeard((e) => {
    heard.push(e);
    if (heard.length > HEARD_KEPT) heard.shift();
  });
  // each change of the phone's vibra and sound, from every status the store takes (polling `state()` would miss one
  // that came a slice after another)
  const edges: Edge[] = [];
  let was: { vibra: boolean; sound: boolean } | null = null;
  store.subscribe((s) => {
    const st = s.phone?.status;
    if (!st) {
      was = null;
      return;
    }
    for (const what of ["vibra", "sound"] as const) {
      if (was?.[what] === st[what]) continue;
      edges.push({
        what,
        on: st[what],
        first: was === null,
        guest_ms: st.guest_ms,
        at: performance.now(),
        ...pacing(core.debugState()),
      });
      if (edges.length > EDGES_KEPT) edges.shift();
    }
    was = { vibra: st.vibra, sound: st.sound };
  });
  // each image download's largest `done` and `resumed` since it began, from every change of its transfer (polling
  // `state()` misses a download cut, resumed and ended between two readings); a transfer running again after one that
  // was not starts a new record
  const transfers: Record<string, { most: number; resumed: number }> = {};
  let before = store.getState().images.transfers;
  store.subscribe((s) => {
    const now = s.images.transfers;
    if (now === before) return;
    for (const [id, t] of Object.entries(now)) {
      if (t.kind !== "running") continue;
      const going = before[id]?.kind === "running" ? transfers[id] : undefined;
      const r = going ?? { most: 0, resumed: 0 };
      transfers[id] = { most: Math.max(r.most, t.done), resumed: Math.max(r.resumed, t.resumed) };
    }
    before = now;
  });
  Object.defineProperty(window, "__ngfxe", {
    configurable: true,
    value: Object.freeze({
      version: 6,
      state: () => testState(store.getState(), core),
      probe,
      hash,
      scene: sceneForTests,
      hit: hitForTests,
      touch: touchForTests,
      moves: movesForTests,
      runFor: (ms: number) => {
        store.getState().phoneCommand({ cmd: "run_for", ms });
      },
      make: (image: string, name?: string, dsp?: DspMode) => store.getState().makeNew(image, false, name, dsp),
      haptics: () => haptics?.facts() ?? null,
      // the buzz alone, offline, at a level (decibels; none: the model's own, 0 dB)
      buzz: async (seconds: number, edges: number[], db = 0) =>
        wavBase64(await renderBuzz(seconds, edges, 48_000, db), 48_000),
      // the machine running again after `runFor` stopped it, with no key: a modal dialog keeps the keyboard from the
      // app
      resume: () => {
        store.getState().phoneCommand({ cmd: "resume" });
      },
      heard: () => [...heard],
      edges: () => edges.map((e) => ({ ...e })),
      transfers: () => Object.fromEntries(Object.entries(transfers).map(([id, r]) => [id, { ...r }])),
      // the skin editor shown: its document as the text a save would send (null: no editor shown)
      skinEditor: Object.freeze({ text: () => editorText() }),
      // the page's next context made with this output latency hint, seconds (`latencyForTests`); anything but a
      // positive number clears it. Returns the hint in force.
      audioLatency: (seconds: unknown) => {
        latencyForTests = typeof seconds === "number" && Number.isFinite(seconds) && seconds > 0 ? seconds : null;
        return latencyForTests;
      },
    }),
  });
}
