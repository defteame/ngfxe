// SPDX-License-Identifier: MPL-2.0
// What the phone view shows of the machine, in words (`ngfxe_app_proto::status`: the status card's rows, the
// connectors, the vibra's and sound's indicators, the screen's dimming), and the step count under the machine time.

import type { OldSnapshot, PhoneState, PhoneStatus, RelayHealth } from "../../core/types";
import { ALL_PHONES } from "../home/words";
import { PLUG_STATE } from "../options/connectorWords";
import { statusLine } from "../options/internet";
import { callWords, callsOf } from "./calls";
import { LEFT_OUT_ROW } from "./leftOutWords";
import { SPEED } from "./meterWords";
import type { SteadyStatus } from "./pulse";
import { relayStatus } from "./relayWords";
import { NO_OUTPUT, TAP_FOR_SOUND } from "./heldWords";

export type Tone = "text" | "dim" | "on" | "warn";

export interface StatusRow {
  label: string;
  value: string;
  tone: Tone;
  /** Signal bars before the value, 0..=4 (the network row). */
  bars?: number;
}

/** `HH:MM:SS` of a count of milliseconds. */
export function clockText(ms: number): string {
  const s = Math.floor(ms / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(Math.floor(s / 3600))}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}

/** Signal bars for a received level (thresholds −70, −80, −90, −100 dBm). */
export function barsOf(dbm: number): number {
  if (dbm >= -70) return 4;
  if (dbm >= -80) return 3;
  if (dbm >= -90) return 2;
  if (dbm >= -100) return 1;
  return 0;
}

/** A step count for people: `1,234,567`. */
export function stepsText(steps: number): string {
  return Math.trunc(steps).toLocaleString("en-US");
}

/** The network as the phone stands to it: the machine's own word for it, but `telephone-off` while the phone's telephone
 *  is switched off, the rest of it running (`PhoneStatus.telephone`): it does not search either then. Until the phone
 *  has told whether it is on, it is no more off than on one whose telephone is all of it. */
export function netOf(s: Pick<PhoneStatus, "net" | "telephone">): PhoneStatus["net"] | "telephone-off" {
  return s.telephone === false ? "telephone-off" : s.net;
}

/** The status as the page reads it. A phone that is switched off while its processors run on (`PhoneStatus.switched_off`)
 *  has its power as far as the machine goes, and to a person it is off, as one that has lost its power is. */
export function statusSeen(s: PhoneStatus): PhoneStatus {
  return s.switched_off === true && s.powered ? { ...s, powered: false } : s;
}

/** The status card's rows in order, and the steps. `relay`: the site's gateway as the web core last reported it (shown
 *  beside the internet's line while a problem lasts). `secondCore`: a second core was asked for (`?secondcore=on`), so
 *  how long the phone has run on it is a row. `dark`: it charges a battery too empty to start (`./emptyBattery.ts`),
 *  so it is off, whatever its power says. `stands`: the phone has failed, so it has no speed. */
export function statusRows(
  s: PhoneStatus,
  relay: RelayHealth | null = null,
  secondCore = false,
  dark = false,
  stands = false,
): StatusRow[] {
  const rows: StatusRow[] = [];
  const on = s.powered && !dark;
  rows.push({ label: "Power", value: on ? "On" : "Off", tone: on ? "on" : "dim" });
  if (s.telephone !== undefined) {
    rows.push({ label: "Telephone", value: s.telephone ? "On" : "Off", tone: s.telephone ? "on" : "dim" });
  }
  const light = (l: number) => (s.powered && l !== 0 ? `${l} %` : "Off");
  rows.push({ label: "Screen light", value: light(s.display_light), tone: "text" });
  rows.push({ label: "Keypad light", value: light(s.keypad_light), tone: "text" });
  rows.push(
    s.vibra
      ? { label: "Vibra", value: `Running (level ${s.vibra_level})`, tone: "warn" }
      : { label: "Vibra", value: "Off", tone: "text" },
  );
  const sound = s.sound && s.sound_hz !== 0 ? `Tone ${s.sound_hz} Hz` : s.sound ? "Playing" : "Silent";
  rows.push({ label: "Sound", value: sound, tone: "text" });
  if (s.dsp_left_out !== undefined) rows.push(LEFT_OUT_ROW);
  let battery: string;
  if (s.battery_cell) {
    const tail = s.charging ? ", charging" : s.charger ? ", charger in" : "";
    battery = `${Math.floor(s.battery_permille / 10)}.${s.battery_permille % 10} %${tail}`;
  } else {
    // no voltage: the boards' reading of a full battery is a stand-in, and some are above what a cell has
    battery = `Full, never drains${s.charging ? ", charging" : ""}`;
  }
  rows.push({ label: "Battery", value: battery, tone: s.charging ? "on" : "text" });
  switch (netOf(s)) {
    case "telephone-off":
      rows.push({ label: "Network", value: "—", tone: "dim", bars: 0 });
      break;
    case "off":
      rows.push({ label: "Network", value: "Off", tone: "dim" });
      break;
    case "searching":
      rows.push({ label: "Network", value: s.powered && s.drawn ? "Searching…" : "—", tone: "dim", bars: 0 });
      break;
    case "registered":
      rows.push({
        label: "Network",
        value: s.net_name === "" ? "Registered" : s.net_name,
        tone: "text",
        bars: barsOf(s.net_dbm),
      });
      break;
  }
  const calls = callsOf(s);
  if (calls.length === 0) rows.push({ label: "Call", value: "None", tone: "dim" });
  for (const [i, c] of calls.entries()) {
    rows.push({
      label: i === 0 ? "Call" : "Second call",
      value: callWords(c, calls.length > 1),
      tone: c.call === "ringing" ? "warn" : c.call === "active" ? "on" : "text",
    });
  }
  // the speed, as its choice is named (`Realtime`, `Unlimited`)
  const speed = SPEED.title;
  if (stands) {
    rows.push({ label: speed, value: "—", tone: "dim" });
  } else if (s.paused) {
    rows.push({ label: speed, value: "Paused", tone: "warn" });
  } else if (s.offscreen) {
    rows.push({ label: speed, value: `${SPEED.unlimited}, offscreen`, tone: "text" });
  } else if (s.speed_pct !== 0 && s.fast) {
    rows.push({ label: speed, value: `${SPEED.unlimited} (${s.speed_pct} %)`, tone: "text" });
  } else if (s.speed_pct !== 0 && s.speed_pct < 97) {
    // this computer cannot keep up: shown, not hidden
    rows.push({ label: speed, value: `${s.speed_pct} % of real time`, tone: "warn" });
  } else {
    rows.push({ label: speed, value: s.fast ? SPEED.unlimited : SPEED.realtime, tone: "text" });
  }
  // the code translator refused by this system: why the phone is slow
  if (s.xlat_refused) rows.push({ label: "Translator", value: `Off: ${s.xlat_refused}`, tone: "warn" });
  rows.push({ label: "Machine time", value: clockText(s.guest_ms), tone: "text" });
  if (secondCore) {
    const ms = s.second_core_ms;
    rows.push(
      ms === undefined
        ? { label: "Second core", value: "Not used yet", tone: "dim" }
        : { label: "Second core", value: `Worked for ${clockText(ms)}`, tone: "text" },
    );
  }
  rows.push({ label: "Steps", value: stepsText(s.steps), tone: "text" });
  // a live source is shown while the phone has it: this computer's camera or microphone is in use
  if (s.live_camera !== null) rows.push({ label: "Camera", value: `LIVE: ${s.live_camera}`, tone: "warn" });
  if (s.live_mic !== null) rows.push({ label: "Microphone", value: `LIVE: ${s.live_mic}`, tone: "warn" });
  // the internet through this computer: what the host fetched for the phone
  if (s.internet) {
    const way = relay === null ? null : relayStatus(relay);
    rows.push({
      label: "Internet",
      value: way === null ? statusLine(s.internet) : `${statusLine(s.internet)}; ${way}`,
      tone: s.internet.last_error || way !== null ? "warn" : "text",
    });
  }
  return rows;
}

/** The headset button's state in words (the plugs' are the configuration's, `PLUG_STATE`). */
const HOOK_WORDS = { none: "No headset", down: "Held down", up: "Up" } as const;

/** A connector's state: lit or not, and its words; undefined for a key that is no connector. `button`: what is plugged
 *  in has a button for the headset's button to press (`buttonIn`). */
export function plugState(
  s: SteadyStatus,
  name: string,
  button = s.headset,
): { on: boolean; words: string } | undefined {
  const w = { ...PLUG_STATE, hook: HOOK_WORDS };
  switch (name) {
    case "charger":
      return { on: s.charger, words: !s.charger ? w.charger.out : s.charging ? w.charger.charging : w.charger.in };
    case "headset":
      return { on: s.headset, words: s.headset ? w.headset.in : w.headset.out };
    case "hook":
      return {
        on: s.hook,
        words: !button ? w.hook.none : s.hook ? w.hook.down : w.hook.up,
      };
    case "usb":
      return { on: s.usb_cable, words: s.usb_cable ? w.usb.in : w.usb.out };
    case "simout":
      return { on: s.sim === "in", words: w.sim[s.sim] };
    default:
      return undefined;
  }
}

type IndicatorKind = "vibra" | "sound";

/** One status bar indicator (the phone's vibra and sound): its value in a few words whose width its slot keeps,
 *  whether it is lit, and its whole state (tooltip and accessible name). */
export interface Indicator {
  kind: IndicatorKind;
  value: string;
  lit: boolean;
  said: string;
}

/** Where the phone's sound goes on this page: through the speakers (`on`), nowhere because the phone's option says so
 *  (`off`) or because the computer has no sound output (`none`), or held back by the browser until a click or key
 *  (`held`: the autoplay rule). */
export type SoundOut = "on" | "off" | "none" | "held";

/** Where a running phone's sound goes: `sound`, its option; `held`, the browser holds the page's sound back. */
export function soundOut(s: Pick<PhoneStatus, "no_sound">, sound: boolean, held: boolean): SoundOut {
  if (!sound) return "off";
  if (s.no_sound !== "") return "none";
  return held ? "held" : "on";
}

/** The indicator's value and words where the sound is not heard. */
const UNHEARD: Readonly<Record<Exclude<SoundOut, "on" | "held">, readonly [value: string, said: string]>> = {
  off: ["Off", "Sound: off"],
  none: ["None", `Sound: ${NO_OUTPUT.charAt(0).toLowerCase()}${NO_OUTPUT.slice(1)}`],
};

/** The status bar's indicators: vibra, sound; a phone that is off lights neither. The sound shows what the phone plays and, where it is not heard (`out`), that it is off or held and how to hear it (a tap
 *  under touch, `touch`; a click elsewhere): a silent phone with its sound on is not muted. */
export function indicators(s: SteadyStatus, out: SoundOut = "on", touch = false): Indicator[] {
  const on = s.powered;
  const off = on ? "" : " (the phone is off)";
  const vibra = on && s.vibra;
  const sound = on && s.sound;
  const pitch = sound && s.sound_hz !== 0;
  return [
    {
      kind: "vibra",
      value: vibra ? "On" : "Off",
      lit: vibra,
      said: `Vibra: ${vibra ? `running (level ${s.vibra_level})` : "off"}${off}`,
    },
    out === "on"
      ? {
          kind: "sound",
          value: pitch ? `${s.sound_hz} Hz` : sound ? "Playing" : "Silent",
          lit: sound,
          said: `Sound: ${pitch ? `tone ${s.sound_hz} Hz` : sound ? "playing" : "silent"}${off}`,
        }
      : {
          kind: "sound",
          value: out === "held" ? "Held" : UNHEARD[out][0],
          lit: false,
          said:
            out !== "held"
              ? UNHEARD[out][1]
              : touch
                ? `Sound held: ${TAP_FOR_SOUND.toLowerCase()}`
                : "Sound held: click to hear it",
        },
  ];
}

/** The screen as its light fades (the core's rule): the percent the face's views dim it to; screenshots are never
 *  dimmed. */
export { dimFactor } from "@ngfxe/core";

/** Whether the phone key at `index` in the face's `names` is down. */
export function keyDown(s: Pick<PhoneStatus, "keys_down">, index: number): boolean {
  return s.keys_down.includes(index);
}

/** A status with nothing on, before the first report. */
export function emptyStatus(): PhoneStatus {
  return {
    powered: false,
    drawn: false,
    display_light: 0,
    keypad_light: 0,
    vibra: false,
    vibra_level: 0,
    sound: false,
    sound_hz: 0,
    charger: false,
    charging: false,
    headset: false,
    usb_cable: false,
    hook: false,
    sim: "none",
    attached: [],
    vbat_mv: 0,
    battery_cell: false,
    battery_permille: 0,
    net: "off",
    net_dbm: 0,
    net_name: "",
    call: "none",
    call_peer: "",
    other_call: "none",
    other_call_peer: "",
    takes_positions: false,
    guest_ms: 0,
    steps: 0,
    speed_pct: 0,
    paused: false,
    fast: false,
    offscreen: false,
    keys_down: [],
    live_camera: null,
    live_mic: null,
    camera_in_use: false,
    mic_in_use: false,
    mic_level: 0,
    internet: null,
    not_kept: "",
    files_gone: false,
    card_not_kept: false,
    no_sound: "",
    links: {
      fbus: { state: { is: "off" }, web_requests: 0, tool_stopped: false },
      ir: { state: { is: "off" }, web_requests: 0, tool_stopped: false },
    },
    compass: "none",
  };
}

/** A failure the window shows with the log's tail and the recovery it offers. */
export function failed(state: PhoneState): boolean {
  return typeof state === "object" && !("reset" in state);
}

/** The snapshot of another version, or of the phone's other DSP or other settings, the phone was to go on from, where
 *  that is why it did not start. */
export function oldSnapshot(state: PhoneState): OldSnapshot | undefined {
  return typeof state === "object" && "old_snapshot" in state ? state.old_snapshot : undefined;
}

/** The settings a snapshot may name (`OldSnapshot.settings`), as the phone's configuration does. */
const SETTINGS: Readonly<Record<string, string>> = {
  network: "Network",
  sim: "SIM card",
  battery: "Battery",
  camera: "Camera input",
};

/** Why such a snapshot isn't gone on from, and what it still gives; `back`: the phone can be set to the DSP it was made
 *  with, which is the other way on. Other settings can always be set back. */
export function oldSnapshotWords({ later, lle, settings, without_card, with_sim }: OldSnapshot, back: boolean): string {
  if (settings != null) {
    const names = settings.flatMap((s) => SETTINGS[s] ?? []);
    return [
      `This phone had other settings when it was taken: ${names.length > 0 ? names.join(", ") : "its network, SIM card, battery or camera"}.`,
      "To go on from it, set them back in the phone's configuration, then start the phone from this snapshot.",
      "Or make a phone from it: its memory is as it was that day.",
      ...beside(without_card, with_sim),
    ].join(" ");
  }
  const [its, now] = lle === true ? ["LLE", "HLE"] : ["HLE", "LLE"];
  const other = lle != null;
  return [
    other
      ? `It was made with the ${its} DSP, and this phone has the ${now} DSP now.`
      : `It was made with ${later ? "a newer" : "an older"} version of ngfxe.`,
    other && back
      ? `To load it, set DSP to ${its} in the phone's configuration, then start the phone from this snapshot. Or make a new phone from it: its memory is as it was that day.`
      : "You can make a new phone from it: its memory is as it was that day.",
    ...beside(without_card, with_sim),
  ].join(" ");
}

/** Beside the offer of a phone made from the snapshot: the one it is of, where that starts with a memory it kept
 *  (`startsAsSaved`, `../../store/phones.ts`). Not that its memory is the newer one: a phone put back to an earlier
 *  snapshot, or one whose options kept nothing for a while, has the older. */
export const PHONE_STAYS = `The phone itself is still in ${ALL_PHONES}, with its memory as last saved.`;

/** Of a phone that the page started again by itself, its browser having closed the page while it ran
 *  (`../../features/phone/stage/BackNote.tsx`): in a phone's bar, and wherever there is room for why. */
export const CAME_BACK_SHORT = "The phone started again.";
export const CAME_BACK = `The browser closed the page. ${CAME_BACK_SHORT}`;

/** What a phone made from a snapshot has beside its memory. */
function beside(withoutCard: boolean, withSim: boolean): string[] {
  return [
    ...(withSim ? ["The SIM card is as it is now."] : []),
    ...(withoutCard ? ["The memory card isn't in the snapshot, so the new phone has none."] : []),
  ];
}

/** A start refused for the camera's picture, by the test card's name in Configuration (`CAMERA_CHOICES`). */
const CAMERA_REFUSED =
  "This phone can't start with the chosen camera. Set the camera to the test card and start it again.";

/** A start the core refused: no phone runs there. */
export function notStarted(state: PhoneState): boolean {
  return typeof state === "object" && ("refused" in state || "camera_refused" in state || "old_snapshot" in state);
}

/** A failure's title and words (the phone window's failure view); `back` as in `oldSnapshotWords`. */
export function failureText(state: PhoneState, back = false): { title: string; why: string } | undefined {
  if (typeof state !== "object" || "reset" in state) return undefined;
  if ("refused" in state) return { title: "The phone did not start", why: state.refused.join("\n") };
  // its line, with the command line's option, is in the failure view's log
  if ("camera_refused" in state) return { title: "The phone did not start", why: CAMERA_REFUSED };
  if ("old_snapshot" in state)
    return { title: "This snapshot can't be continued", why: oldSnapshotWords(state.old_snapshot, back) };
  if ("ended" in state) return { title: "Run ended", why: state.ended };
  // the report is in the log under the text
  if ("sound_stopped" in state)
    return {
      title: "The phone has stopped",
      why: "Its sound processor stopped at something ngfxe can't run yet. Start the phone again to go on.",
    };
  if ("broken" in state) return { title: "The phone stopped working", why: state.broken };
  return { title: "The emulator failed", why: state.panicked };
}

/** The state's name for the test drivers (`opening`, `running`, `closed`, `failed: …`). */
export function stateName(state: PhoneState): string {
  if (typeof state === "string") return state;
  const f = failureText(state);
  return `failed: ${f?.title ?? ""}: ${f?.why ?? ""}`;
}
