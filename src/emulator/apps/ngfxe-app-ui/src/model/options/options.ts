// SPDX-License-Identifier: MPL-2.0
// A phone's options as the launcher offers them (`ngfxe_app_model::options`): defaults and the check, so the launcher
// says what is wrong before Power on (the core checks again with the same words, and alone knows whether a chosen file
// is still stored). The defaults, largest scale and codec names are generated (`DEFAULT_OPTIONS`, `MAX_SCALE`,
// `SPEECH_CODECS`); the check twins `PhoneOptions::check`, held to it by `@ngfxe/core/options-cases.json`
// (`./options.test.ts`).

import { samePort } from "./links";
import { DEFAULT_OPTIONS, MAX_SCALE, SPEECH_CODECS } from "@ngfxe/core";

import type { Face, PhoneOptions } from "../../core/types";

/** The defaults (`PhoneOptions::default`): memory kept, operator network with the internet, the test SIM (PIN 1234 if
 *  asked), a pinned battery (80 % for a cell), this device's camera and microphone asked for when used, sound on, as
 *  large as fits, the phone's photo where it has one. */
export function defaultOptions(): PhoneOptions {
  return { ...DEFAULT_OPTIONS };
}

/** What a new phone with `face` starts with: the defaults, with pages converted where its browser reads WML alone, as
 *  hardly a site of today's web opens on it as served, where some pages as served end its browser, and where an article
 *  as served shows no text for a minute (the face's `abilities`). */
export function defaultsFor(face: Pick<Face, "abilities"> | null): PhoneOptions {
  const o = defaultOptions();
  const can = face?.abilities;
  const converted = can?.html === false || can?.pages_end_browser === true || can?.pages_slow === true;
  return converted ? { ...o, internet_content: "adapted" } : o;
}

/** A speech codec's words by its options name (`--net codec=`): an AMR mode by its rate, others in capitals (FR, EFR).
 *  `note`: in brackets after it. */
export function codecWords(name: string, note = ""): string {
  const words = name.startsWith("amr") ? `AMR ${name.slice(3)}` : name.toUpperCase();
  return note === "" ? words : `${words} (${note})`;
}

/** The speech codecs a call can use (`SPEECH_CODECS`, from `SpeechCodec::ALL`), each a `PhoneOptions.codec` value and
 *  its words. The first is the default, kept as no codec named. */
export const CODECS: readonly (readonly [string, string])[] = SPEECH_CODECS.map((name, i) =>
  i === 0 ? ["", codecWords(name, "default")] : [name, codecWords(name)],
);

/** A codec as the form's select holds it: the default as no codec named. */
export function codecValue(codec: string): string {
  return codec === SPEECH_CODECS[0] ? "" : codec;
}

export function pinOk(pin: string): boolean {
  return /^[0-9]{4,8}$/.test(pin);
}

/** Where a link can listen: `PORT` (0..65535) or `ADDR:PORT`, ADDR an IPv4 address, `localhost` or `*`
 *  (`ngfxe_emu_session::spec::parse_listen`). */
export function listenOk(spec: string): boolean {
  const at = spec.lastIndexOf(":");
  const addr = at < 0 ? undefined : spec.slice(0, at);
  const port = at < 0 ? spec : spec.slice(at + 1);
  const portOk = /^[0-9]{1,5}$/.test(port) && Number(port) <= 65535;
  const addrOk =
    addr === undefined ||
    addr === "localhost" ||
    addr === "*" ||
    (/^[0-9]{1,3}(\.[0-9]{1,3}){3}$/.test(addr) && addr.split(".").every((o) => Number(o) <= 255));
  return portOk && addrOk;
}

/** What is wrong with the options, in the core's words, or null (`PhoneOptions::check`, without the files' existence).
 */
export function checkOptions(o: PhoneOptions): string | null {
  if (o.network && o.network_name.includes(",")) return "No commas in the operator name.";
  if (o.sim === "pin" && !pinOk(o.pin)) return "The SIM PIN is 4 to 8 digits.";
  if (
    o.battery === "cell" &&
    (o.battery_percent > 100 || o.battery_percent < 0 || !Number.isInteger(o.battery_percent))
  )
    return "The battery charge is 0 to 100 %.";
  if (o.camera === "file" && o.camera_file === "") return "Choose a picture file.";
  if (o.scale > MAX_SCALE) return `Size: 1× to ${MAX_SCALE}×.`;
  const bad = [o.fbus_tcp, o.ir_tcp].find((a) => a !== "" && !listenOk(a));
  if (bad !== undefined) return `${bad}: use PORT or ADDR:PORT.`;
  if (samePort(o.fbus_tcp, o.ir_tcp)) return "The FBUS cable and infrared need different ports.";
  if (o.codec !== "" && !(SPEECH_CODECS as readonly string[]).includes(o.codec))
    return `${o.codec} is not a speech codec: fr, efr or amr12.2 … amr4.75.`;
  return null;
}
