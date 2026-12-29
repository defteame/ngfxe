// SPDX-License-Identifier: MPL-2.0
// A phone's options in short words: the configuration's sections (each option in exactly one), each section's summary
// (what a new phone's dialog shows for a closed section), and which sections differ from a new phone's defaults
// (`DEFAULT_OPTIONS`, generated from the Rust). The words are short forms of the form's own (`ConfigForm.tsx`).

import type { Face, FaceSensor, PhoneOptions, DspMode } from "../../core/types";
import { DEFAULT_DSP } from "./dsp";
import { CONFIG_ITEMS, SPEECH_CODECS } from "@ngfxe/core";

import { where } from "../library/words";
import { LOOK_NAMES } from "../skin/looks";
import { lcdStrengthOf } from "./lcdStrength";
import { codecValue, codecWords, defaultOptions, defaultsFor } from "./options";
import { popPortChoiceOf } from "./plugs";
import { soundsOn } from "./soundsKept";

export type SectionId = "phone" | "network" | "sim" | "media" | "sensors" | "looks" | "pc";

/** The sections in order, each with its title and options (the Phone section also holds the DSP, the page's choice). */
export const SECTIONS: readonly { id: SectionId; title: string; fields: readonly (keyof PhoneOptions)[] }[] = [
  { id: "phone", title: "Phone", fields: ["keep_state", "cover"] },
  {
    id: "network",
    title: "Network and internet",
    fields: ["network", "network_name", "internet_host", "internet_content", "poc", "relay", "codec", "far_end"],
  },
  { id: "sim", title: "SIM and power", fields: ["sim", "pin", "sim_holder", "battery", "battery_percent", "charger"] },
  {
    id: "media",
    title: "Sound and media",
    fields: [
      "sound",
      "headset",
      "usb_cable",
      "bluetooth_headset",
      "pop_port",
      "mic_file",
      "camera",
      "camera_file",
      "camera_access",
      "mic_access",
      "keep_sounds",
      "sounds_kept",
      "buzzer",
    ],
  },
  { id: "sensors", title: "Sensors", fields: ["sensors"] },
  { id: "looks", title: "Look and feel", fields: ["look", "skin", "views", "scale", "realistic_lcd", "lcd_strength"] },
  { id: "pc", title: "PC tools", fields: ["fbus_tcp", "ir_tcp", "link_log"] },
];

/** What *PC tools* is for, at its top: the programs it serves and what to do, with `infrared` where the phone has it. */
export const pcToolsNote = (infrared: boolean): string =>
  `For PC programs that talk to a Nokia by its cable${infrared ? " or infrared" : ""}, such as Gammu or gnokii. Turn ` +
  `${infrared ? "a link" : "the cable"} on, then point the program at its port.`;

/** The options no section holds: the hardware revision, chosen above the form, and Send by, chosen in the install
 *  queue's head. */
export const APART: readonly (keyof PhoneOptions)[] = ["board", "send_by"];

export function sectionTitle(id: SectionId): string {
  return SECTIONS.find((s) => s.id === id)?.title ?? id;
}

/** What the words depend on beyond the options: where the internet goes (null: the host has none), whether the host has
 *  the relay and the phone Java apps to use it, whether the phone has push to talk, which of the cover's and the
 *  Pop-Port's lines it has, whether it has a camera (it does where none says otherwise), infrared, and a battery that
 *  can start at a given charge (likewise), whether its display is a monochrome glass, whether it has a buzzer, whether
 *  it has Bluetooth, the world settings its face lists, and whether it is the desktop app's window (where a phone that
 *  does not say keeps no captured sounds). */
export interface SummaryHost {
  internet: "server" | "computer" | null;
  relay: boolean;
  ptt?: boolean;
  cover: boolean;
  popPort: boolean;
  camera?: boolean;
  infrared?: boolean;
  batteryCharge?: boolean;
  glass: boolean;
  buzzer?: boolean;
  bluetooth?: boolean;
  sensors?: readonly FaceSensor[];
  desktop?: boolean;
}

/** A host with neither the internet nor the relay, and a phone with neither connector and a colour display. */
export const NO_HOST: SummaryHost = { internet: null, relay: false, cover: false, popPort: false, glass: false };

/** The options as they act: a value another switches off (a PIN with none asked, the internet without the operator
 *  network, a charge with the battery pinned…) counts as its default, so it neither shows nor counts as changed. */
function acting(o: PhoneOptions, host: SummaryHost): PhoneOptions {
  const d = defaultOptions();
  const network = o.network;
  const viaHost = network && o.internet_host && host.internet !== null;
  const sounds = soundsOn(o, host.desktop === true);
  const camera = host.camera === false ? d : o;
  const ir_tcp = host.infrared === false ? d.ir_tcp : o.ir_tcp;
  const battery = host.batteryCharge === false ? d : o;
  return {
    ...o,
    network_name: network ? o.network_name : d.network_name,
    internet_host: viaHost,
    internet_content: network ? o.internet_content : d.internet_content,
    // a phone without push to talk never asks for the service
    poc: host.ptt === true ? network && o.poc : d.poc,
    relay: viaHost && host.relay && o.relay,
    codec: codecValue(o.codec),
    far_end: o.far_end === "number" ? "" : o.far_end,
    pin: o.sim === "pin" ? o.pin : d.pin,
    // a battery that stays full, whatever was chosen
    battery: battery.battery,
    battery_percent: battery.battery === "cell" ? battery.battery_percent : d.battery_percent,
    camera: camera.camera,
    camera_file: camera.camera === "file" ? camera.camera_file : d.camera_file,
    camera_access: camera.camera_access,
    ir_tcp,
    link_log: (o.fbus_tcp !== "" || ir_tcp !== "") && o.link_log,
    cover: host.cover && o.cover,
    pop_port: host.popPort ? o.pop_port : d.pop_port,
    // a card kept removed only where there is a card
    sim_holder: o.sim === "none" ? d.sim_holder : o.sim_holder,
    // captured sounds as the host keeps them where the phone does not say; how many only while it keeps any
    keep_sounds: sounds,
    sounds_kept: sounds ? o.sounds_kept : d.sounds_kept,
    // a colour display looks the same either way, and flat pixels have nothing to be strong
    realistic_lcd: host.glass ? o.realistic_lcd : d.realistic_lcd,
    lcd_strength: host.glass && o.realistic_lcd ? lcdStrengthOf(o) : d.lcd_strength,
    // a phone without a buzzer sounds the same either way
    buzzer: host.buzzer === true ? o.buzzer : d.buzzer,
    // nor does one without Bluetooth know of a wireless headset
    bluetooth_headset: host.bluetooth === true ? o.bluetooth_headset : d.bluetooth_headset,
  };
}

/** The defaults a new phone is measured against: `DEFAULT_OPTIONS` and LLE, the phone's own DSP code (the dialog holds
 *  it to the build's offer). */
export interface Defaults {
  options: PhoneOptions;
  dsp: DspMode;
}

/** The defaults of a new phone with `face`, as the host has them (`acting` drops the internet where the host has
 *  none). */
export function newDefaults(face: Pick<Face, "abilities"> | null): Defaults {
  return { options: defaultsFor(face), dsp: DEFAULT_DSP };
}

/** The sections changed from the defaults with a new phone's card among them: a card other than the one it starts with
 *  (`card`: whether one was chosen) marks *SIM and power*, where its row is. */
export function withCard(changed: ReadonlySet<SectionId>, card: boolean): Set<SectionId> {
  return card ? new Set([...changed, "sim"]) : new Set(changed);
}

/** The sections whose options (and the Phone section's DSP) differ from `defaults`, as they act. */
export function changedSections(o: PhoneOptions, dsp: DspMode, defaults: Defaults, host: SummaryHost): Set<SectionId> {
  const a = acting(o, host);
  const b = acting(defaults.options, host);
  const same = (k: keyof PhoneOptions) => JSON.stringify(a[k]) === JSON.stringify(b[k]);
  const out = new Set<SectionId>();
  for (const s of SECTIONS) {
    if (!s.fields.every(same) || (s.id === "phone" && dsp !== defaults.dsp)) out.add(s.id);
  }
  return out;
}

/** The other side of a call, short (the default, by number, says nothing). */
const FAR_END: Record<string, string> = { echo: "echo calls", idle: "silent calls" };

/** The other side of a call: each `PhoneOptions.far_end` value and its words in the select; the first is the default,
 *  kept as none named. */
export const FAR_ENDS: readonly (readonly [string, string])[] = [
  ["", "By number (default)"],
  ["echo", "Echo"],
  ["idle", "Silence"],
];

/** The internet in a phrase: through the host's way, or the operator's services alone. */
function internetPhrase(a: PhoneOptions, host: SummaryHost): string {
  if (a.internet_host) return `internet through ${host.internet === "server" ? "ngfxe's gateway" : where(true).here}`;
  return "operator services only";
}

function micWords(v: string): string {
  if (v === "") return "test sound";
  if (v === "none") return "silence";
  if (v === "live") return "your microphone";
  if (v === "ask") return "ask when used";
  return "a sound file";
}

function cameraWords(v: string): string {
  switch (v) {
    case "pattern":
      return "test card";
    case "none":
      return "none";
    case "file":
      return "a picture file";
    case "live":
      return "your camera";
    case "ask":
      return "ask when used";
    default:
      return v;
  }
}

/** The world settings in short words: compass heading, field (the Earth's where none is set) and temperature, each as
 *  set, else the face's default. */
export function sensorsWords(
  set: Readonly<Record<string, number | undefined>> | undefined,
  sensors: readonly FaceSensor[],
): string[] {
  const value = (s: FaceSensor) => set?.[s.name] ?? s.default;
  return sensors.flatMap((s) => {
    const v = value(s);
    switch (s.name) {
      case "heading":
        return [`Compass: ${String(Math.round(v / 10) % 360)}°`];
      case "field":
        return [set?.[s.name] === undefined ? "Earth's field" : `${String(v)} mG field`];
      case "temperature":
        return [`${(v / 10).toFixed(v % 10 === 0 ? 0 : 1)} °C`];
      default:
        return [];
    }
  });
}

/** A section's values in a line (`look`: the look's name as the form says it; `size`: the running phone's size). */
export function sectionSummary(
  id: SectionId,
  o: PhoneOptions,
  dsp: DspMode,
  host: SummaryHost,
  look = "",
  size = "",
): string {
  const a = acting(o, host);
  const d = acting(defaultOptions(), host);
  const parts: (string | false)[] = [];
  switch (id) {
    case "phone":
      parts.push(
        dsp === "lle" ? "LLE DSP" : "HLE DSP",
        a.keep_state ? "memory kept" : "memory not kept",
        a.cover && "cover fitted",
      );
      break;
    case "network":
      if (!a.network) {
        parts.push("No operator network");
        break;
      }
      parts.push(
        a.network_name === "" ? "Test network" : `“${a.network_name}”`,
        internetPhrase(a, host),
        a.internet_content !== d.internet_content &&
          (a.internet_content === "served" ? "pages not converted" : "pages converted"),
        a.poc !== d.poc && (a.poc ? "push-to-talk" : "no push-to-talk"),
        a.internet_host &&
          host.relay &&
          a.relay !== d.relay &&
          (a.relay ? "direct connections" : "no direct connections"),
        a.codec !== "" && codecWords(a.codec),
        FAR_END[a.far_end] ?? false,
      );
      break;
    case "sim":
      parts.push(
        a.sim === "none" ? "No SIM card" : a.sim === "pin" ? `Test SIM, PIN ${a.pin}` : "Test SIM",
        !a.sim_holder && "SIM card removed",
        a.battery === "cell" ? `battery charged to ${a.battery_percent} %` : "full battery",
        a.charger && "charger plugged in",
      );
      break;
    case "media":
      parts.push(
        a.sound ? "Sound on" : "Sound off",
        a.buzzer === "softer" && "softer buzzer",
        // the Pop-Port's one choice: the basic headset, the USB cable or an identified accessory
        popPortChoiceOf(a) !== "" && `${popPortChoiceOf(a).replaceAll("-", " ").replace("usb", "USB")} plugged in`,
        a.bluetooth_headset && "Bluetooth headset",
        `microphone: ${micWords(a.mic_file)}`,
        host.camera !== false && `camera: ${cameraWords(a.camera)}`,
        // captured sounds where they differ from the host's way: none kept, or how many
        a.keep_sounds === true
          ? (a.sounds_kept !== defaultOptions().sounds_kept || !soundsOn({}, host.desktop === true)) &&
              `${String(a.sounds_kept)} captured sounds kept`
          : soundsOn({}, host.desktop === true) && "no captured sounds kept",
      );
      break;
    case "sensors":
      parts.push(...sensorsWords(o.sensors, host.sensors ?? []));
      break;
    case "looks":
      parts.push(
        look !== "" ? look : LOOK_NAMES[a.look],
        a.views.length > 1 && `${a.views.length} views`,
        size !== "" ? size : a.scale === 0 ? "Fit" : `${a.scale}×`,
        !a.realistic_lcd && "flat LCD pixels",
        a.lcd_strength !== d.lcd_strength && `LCD strength ${String(a.lcd_strength)} %`,
      );
      break;
    case "pc":
      if (a.fbus_tcp === "" && a.ir_tcp === "") {
        parts.push("None");
        break;
      }
      parts.push(
        a.fbus_tcp !== "" && `FBUS cable on ${a.fbus_tcp}`,
        a.ir_tcp !== "" && `infrared on ${a.ir_tcp}`,
        a.link_log && "traffic logged",
      );
      break;
  }
  return parts.filter((p): p is string => p !== false && p !== "").join(" · ");
}

/** Two options in the form's order (the core's table's). */
export function formOrder(a: string, b: string): number {
  const at = (id: string) => CONFIG_ITEMS.findIndex((i) => i.id === id);
  return at(a) - at(b);
}

const onOff = (on: boolean) => (on ? "on" : "off");

/** A change waiting for the restart, as its row names it, with its new value (`Memory: not kept`); null for an unknown
 *  option. */
export function changeWords(id: string, o: PhoneOptions, dsp: DspMode): string | null {
  switch (id) {
    case "dsp":
      return `DSP: ${dsp === "lle" ? "LLE" : "HLE"}`;
    case "keep_state":
      return `Memory: ${o.keep_state ? "kept" : "not kept"}`;
    case "network":
      return `Network: ${onOff(o.network)}`;
    case "network_name":
      return `Operator name: ${o.network_name === "" ? "default" : `“${o.network_name}”`}`;
    case "internet_host":
      return `Internet: ${onOff(o.internet_host)}`;
    case "internet_content":
      return `Convert pages: ${onOff(o.internet_content === "adapted")}`;
    case "poc":
      return `Push-to-talk: ${onOff(o.poc)}`;
    case "relay":
      return `Direct connections: ${onOff(o.relay)}`;
    case "codec":
      return `Call speech codec: ${codecWords(codecValue(o.codec) === "" ? SPEECH_CODECS[0] : o.codec)}`;
    case "far_end": {
      const v = o.far_end === "number" ? "" : o.far_end;
      return `Other side of a call: ${v === "" ? "by number" : (FAR_ENDS.find(([k]) => k === v)?.[1] ?? v).toLowerCase()}`;
    }
    case "sim":
    case "pin":
      return `SIM card: ${o.sim === "none" ? "none" : o.sim === "pin" ? `test SIM, PIN ${o.pin}` : "test SIM"}`;
    case "battery":
    case "battery_percent":
      return `Battery: ${o.battery === "cell" ? `charged to ${o.battery_percent} %` : "full"}`;
    case "sound":
      return `Sound: ${onOff(o.sound)}`;
    case "mic_file":
      return `Microphone input: ${micWords(o.mic_file)}`;
    case "camera":
    case "camera_file":
      return `Camera input: ${cameraWords(o.camera)}`;
    case "fbus_tcp":
      return `FBUS cable: ${o.fbus_tcp === "" ? "off" : o.fbus_tcp}`;
    case "ir_tcp":
      return `Infrared: ${o.ir_tcp === "" ? "off" : o.ir_tcp}`;
    case "link_log":
      return `Log their traffic: ${onOff(o.link_log)}`;
    default:
      return null;
  }
}
