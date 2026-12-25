// SPDX-License-Identifier: MPL-2.0
// A connector's words for the configuration and the status: a plug's row (the SIM card holder, the charger, a headset
// socket's headset), its state, and the Pop-Port's one choice (none, the basic headset, the USB cable, an identified
// accessory).

import type { HeadsetView } from "../../core/types";

/** A plug's state in words: a SIM card's, a charger's (with its charging), a headset's, a USB cable's. */
export const PLUG_STATE = {
  sim: { in: "Inserted", out: "Removed", none: "None" },
  charger: { in: "Plugged in", out: "Unplugged", charging: "Charging" },
  headset: { in: "Plugged in", out: "Unplugged" },
  usb: { in: "Plugged in", out: "Unplugged" },
} as const;

export const SIM_NONE_REASON = "Choose a SIM card above first";

/** The codes the test SIM starts with (`ngfxe-part-sim`'s `minisim::codes`), said under its choice: a phone whose PIN
 *  request is on asks for the PIN at every start. "At first", as both can be changed in the phone. Where the row's field
 *  gives the PIN, the second code alone. */
export const SIM_CODES = {
  test: "At first the PIN is 1234 and PIN2 is 5678.",
  pin: "At first PIN2 is 5678.",
} as const;

/** A plug's row by its connector's kind, the SIM card holder's, the charger jack's or the headset socket's: its
 *  configuration item and label (`SIM card inserted`, `Charger plugged in`). The Pop-Port's is its one choice
 *  (`popPortChoices`). */
export function plugRow(kind: string, title: string): { id: string; label: string } {
  if (kind === "sim-holder") return { id: "sim_holder", label: "SIM card inserted" };
  return { id: kind === "headset-jack" ? "headset" : "charger", label: `${title} plugged in` };
}

/** What each identified accessory is, by id. The build's table says which a phone offers. */
const ACCESSORY_WORDS: Readonly<Record<string, string>> = {
  "identified-headset": "a headset the phone recognises",
  loopset: "a neck loop for a hearing aid's telecoil",
  handsfree: "a speakerphone",
  "car-kit": "a car handsfree",
  "music-stand": "a stand with loudspeakers",
};

/** The identified accessory in a few words (`Car kit: a car handsfree`), else its title. Shown under the Pop-Port's
 *  choice. */
export function accessoryWords(id: string, title: string): string {
  const words = ACCESSORY_WORDS[id];
  return words === undefined ? title : `${title}: ${words}`;
}

/** The wireless headset near a phone with Bluetooth: its row, its switch while the phone runs, and what a person needs
 *  to pair it (`Device::headset`, ngfxe-pc's src/bluetooth/station.rs). */
export const BLUETOOTH_HEADSET = {
  title: "Bluetooth headset",
  near: "Near the phone",
  running: "Bluetooth headset near the phone",
  note: "The phone finds it as ngfxe Headset. Its code is 0000.",
  press: "Press the Bluetooth headset button",
} as const;

/** How that headset stands, beside its button: a call on it, taken up by the phone, or why the button does nothing. */
export function headsetWords(v: HeadsetView | null): string {
  if (v?.call === true) return "In a call";
  return v?.connected === true ? "Connected" : "Not connected";
}

export const POP_PORT_NONE = "None";

/** The Pop-Port row's help. */
export const POP_PORT_NOTE = "Plug in or pull out while the phone runs.";

/** The Pop-Port's choices: none, the basic headset and the USB cable where the phone takes one, then each identified
 *  accessory by its title, one whose title another has already named apart (`Headset, identified`), so no two share a
 *  label. */
export function popPortChoices(
  options: readonly { id: string; title: string; identified: boolean }[],
): { value: string; label: string }[] {
  const out: { value: string; label: string }[] = [{ value: "", label: POP_PORT_NONE }];
  for (const a of options.filter((x) => !x.identified)) out.push({ value: a.id, label: a.title });
  for (const a of options.filter((x) => x.identified)) {
    const label = out.some((c) => c.label === a.title) ? `${a.title}, identified` : a.title;
    out.push({ value: a.id, label });
  }
  return out;
}
