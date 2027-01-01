// SPDX-License-Identifier: MPL-2.0
// This device's camera and microphone, live: the store's own slice, spread into `store.ts`. It holds the devices the
// browser lists once allowed (`getUserMedia`, then `enumerateDevices`, whose labels exist only after the permission),
// the one chosen of each, the browser's answer (said under each choice), and the streams given to the core at Power on,
// taken back and stopped when the phone closes. The page's side comes through `Deps.media`, faked in the tests like the
// core.
//
// The options keep only that a source is live (`camera: "live"`, `mic_file: "live"`); which device is this page's
// choice, never the phone folder's. Live media are personal data: the camera and the microphone are open only while a
// phone runs with them, the phone's bar says so (its LIVE pill, from the status), and what the phone took in is never
// kept (its replay log then does not replay).
//
// A host with cameras and microphones of its own (`host_capture`: the desktop's DirectShow and cpal) lists them itself,
// with no prompt. The page names the chosen one to the core (`hostCamera`, `hostMic`), which opens it while a phone
// runs, and the running phone's camera and microphone can be switched (`switchLive`: *Emulator › Camera*,
// *Microphone*). Where the system asks the person itself (`host_asks`: Android), the core says so and what they answered
// (`rightSaid`); the page then asks no question of its own and keeps no answer.
//
// **Asked for when the phone uses them** (`camera: "ask"`, `mic_file: "ask"`, a new phone's default): nothing at Power
// on. The core's status says when the phone starts using its camera (viewfinder, a still) or microphone (a call, the
// recorder), held in the machine's time (`camera_in_use`, `mic_in_use`), and each kind goes
//   idle → asking → live | denied | declined;  live → (not in use for `RELEASE_MS`) → idle
// The browser asks then (its prompt; a grant it keeps opens without one next time); the desktop asks its own question
// the first time (`../features/phone/dialogs/MediaAccessDialog.tsx`), whose answer is kept with the phone
// (`camera_access`, `mic_access`: Allow opens it with no question, Don't allow keeps the phone's own) and changed in
// Status and in the configuration. A refusal is not asked again by itself (the person's Ask again does; allowed in the
// browser's settings since, it opens at the phone's next use), and nothing
// stays open once the phone stops using it (the light goes out). While asked for or refused, the camera sees the test
// card with words (`cameraCard`, drawn by the core) and the microphone the built-in sound; *Use the test card* (or the
// LIVE sign's stop) keeps the phone's own for the rest of the run.
//
// **Changed while the phone runs** (Status, the configuration: `mediaChanged`): the camera's own source goes to the
// core at once (`cameraSource`: the test card, a picture), a kind no longer asked for on demand is let go, the phone's
// use is watched while one is (`watchUses`), and the camera's view is previewed while Status shows it (`wantPreview`,
// `preview`).

import { host as hostOf } from "../core/env";
import type { Core, LiveAttached, PhoneOptions } from "../core/types";
import { thisMachine } from "../model/library/words";
import { ACCESS_ALLOW, ACCESS_DENY } from "../model/options/mediaLive";
import { systemWhere, wasUnasked } from "../model/options/mediaWhere";
import { errorText } from "../shared/lib/text";
import { hostCan } from "./can";
import type {
  AppState,
  AskRefusal,
  AskSide,
  Deps,
  LiveDevice,
  LiveKind,
  LiveOutcome,
  LiveSide,
  LiveState,
  MediaDeps,
} from "./state";

/** How long a kind the phone no longer uses stays open before it is let go, milliseconds (a photo shown, a call
 *  redialled: back within it, the device is kept). */
export const RELEASE_MS = 3000;

/** How long the phone runs on without the host's own camera or microphone before the device counts as failed,
 *  milliseconds. The core says nothing while the system opens a device, which takes a slow computer long, so only time
 *  in which its phone's status comes counts. */
export const HOST_START_MS = 6000;

/** How often the page looks whether the host's device runs, milliseconds: the status comes at least as often. */
export const HOST_LOOK_MS = 250;

/** The words on the camera's card (the core draws them on the test card at the sensor's size). */
export const CARDS = {
  /** The person is asked (the browser's prompt, the app's own). */
  asking: ["CAMERA", "WAITING FOR", "PERMISSION"],
  /** Allowed before: opening. */
  opening: ["CAMERA", "STARTING"],
  /** Refused by the browser. */
  blocked: ["CAMERA BLOCKED", "ALLOW IT IN", "SITE SETTINGS"],
  /** Refused by the system (the desktop's camera did not start). */
  blockedHost: ["CAMERA BLOCKED", "ALLOW IT IN", "WINDOWS SETTINGS"],
  /** The same, by Android. */
  blockedAndroid: ["CAMERA BLOCKED", "ALLOW IT IN", "ANDROID SETTINGS"],
  /** Allowed, and it did not start. */
  failed: ["CAMERA", "DID NOT START"],
  /** No camera. */
  missing: ["NO CAMERA"],
  /** Another program has it. */
  busy: ["CAMERA BUSY", "ANOTHER APP", "HAS IT"],
} as const;

const NAMES: Record<LiveKind, { one: string; many: string; label: string }> = {
  camera: { one: "camera", many: "cameras", label: "Camera" },
  mic: { one: "microphone", many: "microphones", label: "Microphone" },
};

function side(): LiveSide {
  return { devices: [], chosen: null, outcome: null, asking: false, attached: null };
}

function askSide(): AskSide {
  return {
    state: "idle",
    inUse: false,
    prompt: false,
    reason: null,
    refusal: null,
    answered: false,
    unasked: 0,
    folded: false,
  };
}

/** The line under a choice once the browser (or the host itself, `host`) listed its devices. */
function listed(kind: LiveKind, devices: readonly LiveDevice[], host = false): LiveOutcome {
  const n = NAMES[kind];
  const many = `${devices.length} ${devices.length === 1 ? n.one : n.many}`;
  return devices.length === 0
    ? { text: `No ${n.one} is connected`, error: true }
    : { text: host ? `Found: ${many} on ${thisMachine()}` : `Allowed: ${many}`, error: false };
}

/** The browser's refusal in words: what it means here, what to do. */
function refusalText(kind: LiveKind, e: unknown): string {
  const n = NAMES[kind];
  switch (errorName(e)) {
    case "NotAllowedError":
      return `${n.label} blocked: allow it in site settings`;
    case "NotFoundError":
    case "OverconstrainedError":
      return `No ${n.one} is connected`;
    case "NotReadableError":
      return `The ${n.one} is busy: another program has it`;
    case "SecurityError":
      return "Needs HTTPS";
    case "AbortError":
      return `The ${n.one} did not start: choose it again`;
    default:
      return `The ${n.one} is not available: ${errorText(e)}`;
  }
}

/** The browser's refusal of a kind asked for on demand: why (`AskRefusal`), and its words where the bar has none. */
export function askRefusal(kind: LiveKind, e: unknown): { reason: AskRefusal; refusal: string | null } {
  switch (errorName(e)) {
    case "NotAllowedError":
    case "SecurityError":
      return { reason: "blocked", refusal: null };
    case "NotFoundError":
    case "OverconstrainedError":
      return { reason: "missing", refusal: null };
    case "NotReadableError":
      return { reason: "busy", refusal: null };
    default:
      return { reason: "failed", refusal: refusalText(kind, e) };
  }
}

/** The browser's name for an error (`NotAllowedError`), or "". */
function errorName(e: unknown): string {
  return e instanceof Error || e instanceof DOMException ? e.name : "";
}

/** The browser's refusal as a choice's line. */
function refusalOutcome(kind: LiveKind, e: unknown): LiveOutcome {
  return { text: refusalText(kind, e), error: true };
}

/** The slice: its fields and actions over the store's `set` and `get`. */
export function liveSlice(
  set: (partial: Partial<AppState>) => void,
  get: () => AppState,
  core: Pick<
    Core,
    | "attachCamera"
    | "attachMic"
    | "devices"
    | "focusLost"
    | "hostCamera"
    | "hostMic"
    | "cameraCard"
    | "cameraSource"
    | "watchUses"
    | "previewCamera"
  >,
  deps: Deps,
): LiveState {
  /** The host's own devices serve (`host_capture`). */
  const hostOwn = () => hostCan(get(), "host_capture") && core.devices !== undefined;
  /** The system asks the person for the host's devices, so the page does not. */
  const systemAsks = () => hostOwn() && hostCan(get(), "host_asks");
  /** The card's words where the system keeps the camera from the app. */
  const blockedCard = () => (hostOf() === "android" ? CARDS.blockedAndroid : CARDS.blockedHost);
  /** The host's device of a kind named to the core (null: taken back). */
  const hostUse = (kind: LiveKind, name: string | null) => {
    if (kind === "camera") core.hostCamera?.(name);
    else core.hostMic?.(name);
  };
  /** The host's devices named to the core, by kind (taken back at `detachLive`). */
  const hosted = new Set<LiveKind>();
  /** The running phone's sources: each kind's stream and the core's handle of it. */
  const running = new Map<LiveKind, { stream: MediaStream; handle: LiveAttached | null }>();
  const patch = (kind: LiveKind, p: Partial<LiveSide>) => {
    const live = get().live;
    set({ live: { ...live, [kind]: { ...live[kind], ...p } } });
  };
  /** The page's own camera and microphone, where its core takes them (a host that does not is said so). */
  const pageMedia = (): MediaDeps | undefined =>
    get().info?.capabilities.includes("page_capture") === false ? undefined : deps.media;
  const noMedia = (kind: LiveKind): LiveOutcome => ({
    text: `No ${NAMES[kind].one} access here`,
    error: true,
  });
  /** A stream's tracks stopped (the browser's light goes out), and the page told. */
  const shut = (kind: LiveKind, stream: MediaStream) => {
    for (const t of stream.getTracks()) t.stop();
    deps.media?.stopped?.(kind);
  };
  /** A kind's stream let go. */
  const stop = (kind: LiveKind) => {
    const r = running.get(kind);
    running.delete(kind);
    if (r) shut(kind, r.stream);
  };

  /** Names a kind's chosen host device to the core (`host_capture`): null, or why not. */
  const attachHost = async (kind: LiveKind): Promise<string | null> => {
    const n = NAMES[kind];
    if (get().live[kind].devices.length === 0) await get().listLive(kind);
    const s = get().live[kind];
    const id = s.chosen ?? s.devices[0]?.id;
    if (id === undefined) return s.outcome?.text ?? `No ${n.one} is connected`;
    hostUse(kind, id);
    hosted.add(kind);
    patch(kind, { attached: { name: id, description: "" } });
    return null;
  };

  /** Opens a kind's chosen device and gives it to the core: null, or why not. */
  const attach = async (kind: LiveKind, media: MediaDeps): Promise<string | null> => {
    const n = NAMES[kind];
    // a live source kept in the phone's options, not chosen on this page yet: the browser is asked now
    if (get().live[kind].devices.length === 0) await get().askLive(kind);
    const s = get().live[kind];
    const id = s.chosen ?? s.devices[0]?.id;
    if (id === undefined) return s.outcome?.text ?? `No ${n.one} is connected`;
    const label = s.devices.find((d) => d.id === id)?.label ?? `your device's ${n.one}`;
    patch(kind, { asking: true, outcome: { text: `Opening ${label}…`, error: false } });
    try {
      const stream = await media.open(kind, id);
      running.set(kind, { stream, handle: null });
      const h =
        kind === "camera" ? await core.attachCamera(stream, label) : await core.attachMic(stream, label, deps.audio());
      running.set(kind, { stream, handle: h });
      patch(kind, {
        asking: false,
        attached: { name: h.name, description: h.description },
        outcome: listed(kind, s.devices),
      });
      void h.ended.then((why) => {
        // ended by itself (its stream ended, it failed, the core stopped): said under its choice, its stream let go
        if (running.get(kind)?.handle !== h) return;
        stop(kind);
        patch(kind, { attached: null, outcome: { text: `${n.label}: ${why}`, error: true } });
      });
      return null;
    } catch (e) {
      stop(kind);
      const outcome = refusalOutcome(kind, e);
      patch(kind, { asking: false, outcome });
      return outcome.text;
    }
  };

  // --- asked for when the phone uses it ---------------------------------------------------------------------------
  /** Each kind's turn: an answer to an older ask (the browser's, late) is let go. */
  const turns: Record<LiveKind, number> = { camera: 0, mic: 0 };
  /** Each kind's release, while it waits. */
  const releases = new Map<LiveKind, ReturnType<typeof setTimeout>>();
  /** The desktop app's own answer for a kind, kept with the running phone (`camera_access`, `mic_access`). */
  const accessOf = (kind: LiveKind): string => {
    const o = get().phone?.options;
    return (kind === "camera" ? o?.camera_access : o?.mic_access) ?? "";
  };
  /** A new answer is said again, a new use alone isn't (`usesSaid`). */
  const askPatch = (kind: LiveKind, p: Partial<AskSide>) => {
    const asks = get().asks;
    set({ asks: { ...asks, [kind]: { ...asks[kind], folded: false, ...p } } });
  };
  /** The running phone's options ask for this kind on demand. */
  const asksFor = (kind: LiveKind): boolean => {
    const o = get().phone?.options;
    return o !== undefined && (kind === "camera" ? o.camera === "ask" : o.mic_file === "ask");
  };
  /** The words on the camera's card (the microphone has none: it hears the built-in sound). */
  const card = (kind: LiveKind, lines: readonly string[]) => {
    if (kind === "camera") core.cameraCard(lines);
  };
  const unrelease = (kind: LiveKind) => {
    const t = releases.get(kind);
    if (t !== undefined) clearTimeout(t);
    releases.delete(kind);
  };
  /** A kind's device let go now: its stream stopped, the host's closed, the core told. */
  const letGo = (kind: LiveKind) => {
    unrelease(kind);
    const r = running.get(kind);
    running.delete(kind);
    if (r) {
      r.handle?.detach();
      shut(kind, r.stream);
    }
    if (hosted.delete(kind)) hostUse(kind, null);
    if (get().live[kind].attached !== null) patch(kind, { attached: null });
  };
  /** Refused, in words, the card saying so; never asked again by itself. */
  const refuse = (kind: LiveKind, why: { reason: AskRefusal; refusal: string | null }, lines: readonly string[]) => {
    askPatch(kind, { state: "denied", prompt: false, ...why });
    card(kind, lines);
  };
  /** The card's words for the browser's refusal. */
  const refusedCard = (e: unknown): readonly string[] => {
    switch (errorName(e)) {
      case "NotFoundError":
      case "OverconstrainedError":
        return CARDS.missing;
      case "NotReadableError":
        return CARDS.busy;
      default:
        return CARDS.blocked;
    }
  };
  /** The phone no longer uses a kind that is open: let go after `RELEASE_MS` unless it uses it again. */
  const later = (kind: LiveKind) => {
    unrelease(kind);
    releases.set(
      kind,
      setTimeout(() => {
        releases.delete(kind);
        if (get().asks[kind].inUse || get().asks[kind].state !== "live") return;
        letGo(kind);
        askPatch(kind, { state: "idle", unasked: 0 });
      }, RELEASE_MS),
    );
  };
  /** The browser is about to ask: no key stays held under its question (the pointers' keys are the phone view's to let
   *  go of, `../features/phone/PhoneUi.tsx`; the keyboard's the core's). */
  const question = () => {
    set({ questions: get().questions + 1 });
    core.focusLost();
  };
  /** The browser's device opened for the phone (its prompt answered, or a grant it kept). */
  const openPage = async (kind: LiveKind, media: MediaDeps) => {
    const turn = ++turns[kind];
    const n = NAMES[kind];
    try {
      const stream = await media.open(kind, get().live[kind].chosen ?? "");
      if (turn !== turns[kind] || get().asks[kind].state !== "asking") {
        shut(kind, stream);
        return;
      }
      const track = kind === "camera" ? stream.getVideoTracks()[0] : stream.getAudioTracks()[0];
      const label = track !== undefined && track.label !== "" ? track.label : `your device's ${n.one}`;
      running.set(kind, { stream, handle: null });
      const h =
        kind === "camera" ? await core.attachCamera(stream, label) : await core.attachMic(stream, label, deps.audio());
      if (turn !== turns[kind]) {
        h.detach();
        shut(kind, stream);
        return;
      }
      running.set(kind, { stream, handle: h });
      patch(kind, { attached: { name: h.name, description: h.description } });
      askPatch(kind, { state: "live", prompt: false, reason: null, refusal: null, unasked: 0 });
      // the card stays the core's for when the live camera goes: none, the phone's own scene
      card(kind, []);
      if (!get().asks[kind].inUse) later(kind);
      void h.ended.then((why) => {
        // ended by itself (unplugged, the permission withdrawn): refused from now on, said
        if (running.get(kind)?.handle !== h) return;
        letGo(kind);
        refuse(kind, { reason: "failed", refusal: `${n.label}: ${why}` }, CARDS.blocked);
      });
    } catch (e) {
      if (turn !== turns[kind]) return;
      letGo(kind);
      refuse(kind, askRefusal(kind, e), refusedCard(e));
      // refused at once with no prompt: counted, so each Ask again the browser refuses this way changes the bar's words
      askPatch(kind, { unasked: wasUnasked(e) ? get().asks[kind].unasked + 1 : 0 });
    }
  };
  /** The host's own device opened for the phone (`host_capture`, the person having allowed it in the app, or the system
   *  asking them now). */
  const openHost = async (kind: LiveKind) => {
    const turn = ++turns[kind];
    if (get().live[kind].devices.length === 0) await get().listLive(kind);
    if (turn !== turns[kind]) return;
    const s = get().live[kind];
    const id = s.chosen ?? s.devices[0]?.id;
    if (id === undefined) {
      refuse(kind, { reason: "missing", refusal: null }, CARDS.missing);
      return;
    }
    hostUse(kind, id);
    hosted.add(kind);
    patch(kind, { attached: { name: id, description: "" } });
    hostRuns(kind);
  };
  /** The host's device opens for the phone: live, and looked after until it runs. */
  const hostRuns = (kind: LiveKind) => {
    const turn = ++turns[kind];
    askPatch(kind, { state: "live", prompt: false, reason: null, refusal: null });
    card(kind, []);
    if (!get().asks[kind].inUse) later(kind);
    // the host says it runs by naming it in the phone's status; a device the system keeps from the app never is
    let last = get().pulse;
    let without = 0;
    const look = setInterval(() => {
      const { phone, pulse } = get();
      const st = phone?.status;
      const runs = (kind === "camera" ? st?.live_camera : st?.live_mic) != null;
      if (turn !== turns[kind] || get().asks[kind].state !== "live" || runs) {
        clearInterval(look);
        return;
      }
      // no report since the last look (each brings a pulse of its own): the system is still opening it
      if (pulse === last) return;
      last = pulse;
      without += HOST_LOOK_MS;
      if (without < HOST_START_MS) return;
      clearInterval(look);
      letGo(kind);
      // the system allowed it where it asks, so it is the device; else the system keeps it from apps, or another program
      // has it
      if (systemAsks()) refuse(kind, { reason: "failed", refusal: null }, CARDS.failed);
      else refuse(kind, { reason: "blocked", refusal: null }, blockedCard());
    }, HOST_LOOK_MS);
  };
  /** The phone started using a kind it asks for: the person asked, or a grant kept opens it at once. */
  const begin = async (kind: LiveKind) => {
    if (hostOwn()) {
      // the system's question, if it has one, comes of the opening
      const access = systemAsks() ? ACCESS_ALLOW : accessOf(kind);
      if (access === ACCESS_DENY) {
        // the person's kept answer: the phone's own, no question and no bar
        askPatch(kind, { state: "declined", prompt: false, reason: null, refusal: null, answered: true });
        card(kind, []);
      } else if (access === ACCESS_ALLOW) {
        askPatch(kind, { state: "asking", prompt: false, reason: null, refusal: null, answered: false });
        card(kind, CARDS.opening);
        await openHost(kind);
      } else {
        // the app's own question, the first time: its dialog, Allow or Don't allow
        askPatch(kind, { state: "asking", prompt: true, reason: null, refusal: null, answered: false });
        card(kind, CARDS.asking);
      }
      return;
    }
    const media = pageMedia();
    if (!media) {
      refuse(kind, { reason: "failed", refusal: noMedia(kind).text }, CARDS.blocked);
      return;
    }
    // claimed at once: a status said twice before the browser answers asks once
    askPatch(kind, { state: "asking", prompt: true, reason: null, refusal: null });
    const kept = await (media.permission?.(kind) ?? Promise.resolve("unknown" as const)).catch(
      () => "unknown" as const,
    );
    if (get().asks[kind].state !== "asking") return;
    askPatch(kind, { prompt: kept !== "granted" });
    card(kind, kept === "granted" ? CARDS.opening : CARDS.asking);
    // refused for good, it answers without asking
    if (kept === "prompt" || kept === "unknown") question();
    await openPage(kind, media);
  };

  /** Blocked at an earlier use: opened now where the browser allows it since, with no question. */
  const allowedSince = async (kind: LiveKind) => {
    if (hostOwn()) return;
    const kept = await pageMedia()
      ?.permission?.(kind)
      .catch(() => "unknown" as const);
    const { state, inUse } = get().asks[kind];
    if (kept === "granted" && state === "denied" && inUse) await begin(kind);
  };

  return {
    live: { camera: side(), mic: side() },
    asks: { camera: askSide(), mic: askSide() },
    questions: 0,

    usesSaid(now) {
      for (const kind of ["camera", "mic"] as const) {
        const inUse = now[kind];
        const was = get().asks[kind];
        if (inUse === was.inUse) continue;
        // what has folded into its sign stays there: the phone says nothing new by using it once more
        askPatch(kind, { inUse, folded: was.folded });
        if (!asksFor(kind)) continue;
        if (inUse) {
          unrelease(kind);
          if (was.state === "idle") void begin(kind);
          else if (was.reason === "blocked") void allowedSince(kind);
        } else if (was.state === "live") {
          later(kind);
        } else if (was.state === "asking" && was.prompt && hostOwn()) {
          // the app's own prompt goes with the phone's use; the browser's stays until it is answered
          ++turns[kind];
          askPatch(kind, { state: "idle", prompt: false });
          card(kind, []);
        }
      }
    },

    allowAsked(kind) {
      unrelease(kind);
      if (hostOwn()) {
        askPatch(kind, { state: "asking", prompt: false, reason: null, refusal: null, answered: false });
        card(kind, CARDS.opening);
        void openHost(kind);
        return;
      }
      const media = pageMedia();
      if (!media) {
        refuse(kind, { reason: "failed", refusal: noMedia(kind).text }, CARDS.blocked);
        return;
      }
      askPatch(kind, { state: "asking", prompt: true, reason: null, refusal: null });
      card(kind, CARDS.asking);
      question();
      void openPage(kind, media);
    },

    declineAsked(kind) {
      ++turns[kind];
      letGo(kind);
      askPatch(kind, { state: "declined", prompt: false, reason: null, refusal: null, unasked: 0 });
      card(kind, []);
    },

    foldAsk(kind, folded) {
      askPatch(kind, { folded });
    },

    answerAccess(kind, allow) {
      get().changeRunning(
        kind === "camera"
          ? { camera_access: allow ? ACCESS_ALLOW : ACCESS_DENY }
          : {
              mic_access: allow ? ACCESS_ALLOW : ACCESS_DENY,
            },
      );
      if (allow) {
        get().allowAsked(kind);
        return;
      }
      ++turns[kind];
      letGo(kind);
      askPatch(kind, { state: "declined", prompt: false, reason: null, refusal: null, answered: true });
      card(kind, []);
    },

    rightSaid(kind, right) {
      // let go of since (the phone closed, the person chose its own): the answer changes nothing here
      if (!hosted.has(kind)) return;
      const demanded = asksFor(kind);
      switch (right) {
        case "asked":
          question();
          if (!demanded) return;
          askPatch(kind, { state: "asking", prompt: false });
          card(kind, CARDS.asking);
          return;
        case "given":
          if (demanded) hostRuns(kind);
          return;
        case "refused": {
          ++turns[kind];
          letGo(kind);
          if (demanded) {
            refuse(kind, { reason: "blocked", refusal: null }, blockedCard());
            return;
          }
          const label = NAMES[kind].label;
          const text = `${label} access is blocked. Allow it in ${systemWhere(label)}.`;
          patch(kind, { outcome: { text, error: true } });
          get().say(text, true);
        }
      }
    },

    mediaChanged(before, after) {
      // a kind no longer asked for on demand (or no longer this device's): let go, its ask over
      const leave = (kind: LiveKind, was: string, now: string) => {
        if ((was === "ask" || was === "live") && now !== was) {
          ++turns[kind];
          letGo(kind);
          askPatch(kind, { ...askSide(), inUse: get().asks[kind].inUse });
        }
      };
      if (before.camera !== after.camera || (after.camera === "file" && before.camera_file !== after.camera_file)) {
        leave("camera", before.camera, after.camera);
        // the camera's own from now on, then no card over it
        if (after.camera === "pattern") core.cameraSource("pattern");
        else if (after.camera === "file") core.cameraSource("file", after.camera_file);
        if (after.camera !== "ask") card("camera", []);
      }
      if (before.mic_file !== after.mic_file) leave("mic", before.mic_file, after.mic_file);
      const watched = (o: PhoneOptions) => o.camera === "ask" || o.mic_file === "ask";
      if (watched(after) !== watched(before)) core.watchUses(watched(after));
    },

    preview: null,

    wantPreview(on) {
      core.previewCamera(on);
      if (!on) set({ preview: null });
    },

    stopLive() {
      for (const kind of ["camera", "mic"] as const) {
        if (asksFor(kind)) {
          if (get().asks[kind].state === "live") get().declineAsked(kind);
        } else if (running.has(kind) || hosted.has(kind)) {
          letGo(kind);
        }
      }
    },

    async listLive(kind) {
      if (!hostOwn() || !core.devices) return;
      patch(kind, { asking: true });
      try {
        const d = await core.devices();
        const names = kind === "camera" ? d.cameras : d.mics;
        const devices = names.map((name) => ({ id: name, label: name }));
        const was = get().live[kind].chosen;
        const chosen = devices.some((x) => x.id === was) ? was : null;
        const outcome =
          devices.length === 0 && d.error !== null ? { text: d.error, error: true } : listed(kind, devices, true);
        patch(kind, { devices, chosen, asking: false, outcome });
      } catch (e) {
        patch(kind, { asking: false, outcome: refusalOutcome(kind, e) });
      }
    },

    switchLive(kind, id) {
      if (!hostOwn()) return;
      if (id !== null) patch(kind, { chosen: id });
      hostUse(kind, id);
      if (id === null) hosted.delete(kind);
      else hosted.add(kind);
      patch(kind, {
        attached: id === null ? null : { name: id, description: "" },
      });
    },

    async askLive(kind) {
      if (hostOwn()) {
        await get().listLive(kind);
        const first = get().live[kind].chosen ?? get().live[kind].devices[0]?.id ?? null;
        if (first !== null) get().chooseLive(kind, first);
        return;
      }
      const media = pageMedia();
      if (!media) {
        patch(kind, { outcome: noMedia(kind) });
        return;
      }
      patch(kind, { asking: true });
      try {
        const devices = await media.devices(kind);
        const was = get().live[kind].chosen;
        // the one chosen before; else the camera the browser gave, which a phone may list after its front one
        const first = devices.find((d) => d.given) ?? devices[0];
        const chosen = devices.some((d) => d.id === was) ? was : (first?.id ?? null);
        patch(kind, { devices, chosen, asking: false, outcome: listed(kind, devices) });
        if (chosen !== null) get().chooseLive(kind, chosen);
      } catch (e) {
        patch(kind, { asking: false, outcome: refusalOutcome(kind, e) });
      }
    },

    chooseLive(kind, id) {
      patch(kind, { chosen: id });
      get().setDraft(kind === "camera" ? { camera: "live" } : { mic_file: "live" });
    },

    async attachLive() {
      const draft = get().draft;
      const want: LiveKind[] = [];
      if (draft.camera === "live") want.push("camera");
      if (draft.mic_file === "live") want.push("mic");
      if (hostOwn()) {
        for (const kind of want) {
          const why = await attachHost(kind);
          if (why !== null) {
            get().detachLive();
            return why;
          }
        }
        return null;
      }
      const media = pageMedia();
      for (const kind of want) {
        const why = media ? await attach(kind, media) : noMedia(kind).text;
        if (why !== null) {
          if (!media) patch(kind, { outcome: noMedia(kind) });
          get().detachLive();
          return why;
        }
      }
      return null;
    },

    detachLive() {
      // asked for on demand: every ask forgotten with the phone (a late answer is let go)
      for (const kind of ["camera", "mic"] as const) {
        ++turns[kind];
        unrelease(kind);
      }
      const asks = get().asks;
      if (asks.camera.state !== "idle" || asks.mic.state !== "idle" || asks.camera.inUse || asks.mic.inUse)
        set({ asks: { camera: askSide(), mic: askSide() } });
      if (get().preview !== null) set({ preview: null });
      // the host's devices taken back: the core lets them go (the camera's light goes out)
      for (const kind of hosted) hostUse(kind, null);
      hosted.clear();
      const had = [...running.entries()];
      for (const [kind, r] of had) {
        running.delete(kind);
        r.handle?.detach();
        shut(kind, r.stream);
      }
      const live = get().live;
      const back = (kind: LiveKind): LiveSide =>
        live[kind].attached === null
          ? live[kind]
          : { ...live[kind], attached: null, outcome: listed(kind, live[kind].devices, hostOwn()) };
      if (live.camera.attached !== null || live.mic.attached !== null)
        set({ live: { camera: back("camera"), mic: back("mic") } });
    },

    moveLiveSound(context) {
      const r = running.get("mic");
      if (!r?.handle) return;
      const { stream } = r;
      // the old link's end (the core's newer microphone replaces it) is not the stream's
      running.set("mic", { stream, handle: null });
      core.attachMic(stream, r.handle.name, context).then(
        (h) => {
          if (running.get("mic")?.stream !== stream) {
            h.detach();
            return;
          }
          running.set("mic", { stream, handle: h });
          patch("mic", { attached: { name: h.name, description: h.description } });
          void h.ended.then((why) => {
            if (running.get("mic")?.handle !== h) return;
            // ended by itself: said as fits the way it was opened (asked for on demand, or the options' own)
            if (asksFor("mic")) {
              letGo("mic");
              refuse("mic", { reason: "failed", refusal: `${NAMES.mic.label}: ${why}` }, CARDS.blocked);
              return;
            }
            stop("mic");
            patch("mic", { attached: null, outcome: { text: `${NAMES.mic.label}: ${why}`, error: true } });
          });
        },
        (e: unknown) => {
          if (running.get("mic")?.stream !== stream) return;
          if (asksFor("mic")) {
            letGo("mic");
            refuse("mic", askRefusal("mic", e), refusedCard(e));
            return;
          }
          stop("mic");
          patch("mic", { attached: null, outcome: refusalOutcome("mic", e) });
        },
      );
    },
  };
}
