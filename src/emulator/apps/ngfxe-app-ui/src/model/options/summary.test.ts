// SPDX-License-Identifier: MPL-2.0
// The options in short words: every option in exactly one section, each section's line, which sections differ from a
// new phone's defaults, and a change waiting for the restart.

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import type { PhoneOptions } from "../../core/types";
import { defaultOptions } from "./options";
import {
  APART,
  changedSections,
  changeWords,
  NO_HOST,
  newDefaults,
  SECTIONS,
  sectionSummary,
  type SummaryHost,
} from "./summary";

/** A browser's page whose environment names ngfxe's relay (the hosted app), and the desktop app's host. */
const WEB: SummaryHost = { internet: "server", relay: true, ptt: true, cover: false, popPort: false, glass: false };
const DESKTOP: SummaryHost = { ...WEB, internet: "computer", desktop: true };

/** The options a new phone's defaults leave out, unset: the host's way (`keep_sounds`). */
const UNSET = ["keep_sounds"];

/** A new phone's options with `patch`. */
const opts = (patch: Partial<PhoneOptions> = {}): PhoneOptions => ({ ...defaultOptions(), ...patch });

describe("the options' sections", () => {
  it("hold every option once, the hardware revision alone apart (an option added must find its section)", () => {
    const held = SECTIONS.flatMap((s) => s.fields);
    expect(new Set(held).size).toBe(held.length);
    expect([...held, ...APART].sort()).toEqual([...Object.keys(DEFAULT_OPTIONS), ...UNSET].sort());
    expect(SECTIONS.map((s) => s.title)).toEqual([
      "Phone",
      "Network and internet",
      "SIM and power",
      "Sound and media",
      "Sensors",
      "Look and feel",
      "PC tools",
    ]);
  });

  it("say their values in a line: the essentials always, the rest where it differs from the defaults", () => {
    const line = (id: Parameters<typeof sectionSummary>[0], o = opts(), host = WEB) =>
      sectionSummary(id, o, "lle", host);
    expect(line("phone")).toBe("LLE DSP · memory kept");
    expect(sectionSummary("phone", opts({ keep_state: false }), "hle", WEB)).toBe("HLE DSP · memory not kept");
    expect(line("network")).toBe("Test network · internet through ngfxe's gateway");
    expect(line("network", opts(), DESKTOP)).toBe("Test network · internet through this computer");
    expect(line("network", opts(), NO_HOST)).toBe("Test network · operator services only");
    expect(
      line("network", opts({ network_name: "Home", internet_content: "adapted", poc: false, codec: "amr12.2" })),
    ).toBe("“Home” · internet through ngfxe's gateway · pages converted · no push-to-talk · AMR 12.2");
    expect(line("network", opts({ relay: false, far_end: "echo" }))).toBe(
      "Test network · internet through ngfxe's gateway · no direct connections · echo calls",
    );
    expect(line("network", opts({ network: false, network_name: "Home" }))).toBe("No operator network");
    // without the internet beyond the operator, its services alone; the push-to-talk service still the network's
    expect(line("network", opts({ internet_host: false }))).toBe("Test network · operator services only");
    expect(line("network", opts({ internet_host: false, poc: false }))).toBe(
      "Test network · operator services only · no push-to-talk",
    );
    expect(line("sim")).toBe("Test SIM · full battery");
    expect(line("sim", opts({ sim: "pin", pin: "4321", battery: "cell", battery_percent: 35 }))).toBe(
      "Test SIM, PIN 4321 · battery charged to 35 %",
    );
    expect(line("sim", opts({ sim: "none" }))).toBe("No SIM card · full battery");
    expect(line("media", opts({ camera: "pattern", mic_file: "" }))).toBe(
      "Sound on · microphone: test sound · camera: test card",
    );
    expect(line("media", opts({ sound: false, camera: "none", mic_file: "none" }))).toBe(
      "Sound off · microphone: silence · camera: none",
    );
    // how many captured sounds it keeps, where it is not a new phone's
    expect(line("media", opts({ camera: "pattern", mic_file: "", sounds_kept: 50 }))).toBe(
      "Sound on · microphone: test sound · camera: test card · 50 captured sounds kept",
    );
    // kept or not as the host keeps them where the phone does not say: said only where it differs
    const media = { camera: "pattern", mic_file: "" } as const;
    expect(line("media", opts({ ...media, keep_sounds: false, sounds_kept: 50 }))).toBe(
      "Sound on · microphone: test sound · camera: test card · no captured sounds kept",
    );
    expect(line("media", opts({ ...media, keep_sounds: true }))).toBe(
      "Sound on · microphone: test sound · camera: test card",
    );
    expect(line("media", opts(media), DESKTOP)).toBe("Sound on · microphone: test sound · camera: test card");
    expect(line("media", opts({ ...media, keep_sounds: true }), DESKTOP)).toBe(
      "Sound on · microphone: test sound · camera: test card · 20 captured sounds kept",
    );
    // a buzzer's sound where it is not a new phone's; nothing to say on a phone without one
    const soft = opts({ ...media, buzzer: "softer" });
    expect(line("media", soft, { ...WEB, buzzer: true })).toBe(
      "Sound on · softer buzzer · microphone: test sound · camera: test card",
    );
    expect(line("media", soft)).toBe("Sound on · microphone: test sound · camera: test card");
    expect(line("media", opts(media), { ...WEB, buzzer: true })).toBe(
      "Sound on · microphone: test sound · camera: test card",
    );
    // a wireless headset near a phone with Bluetooth
    const near = opts({ ...media, bluetooth_headset: true });
    expect(line("media", near, { ...WEB, bluetooth: true })).toBe(
      "Sound on · Bluetooth headset · microphone: test sound · camera: test card",
    );
    expect(line("media", near)).toBe("Sound on · microphone: test sound · camera: test card");
    expect(line("looks")).toBe("Phone photo · Fit");
    expect(line("looks", opts({ look: "drawn", scale: 3 }))).toBe("Generic · 3×");
    expect(sectionSummary("looks", opts({ views: ["front", "back"] }), "lle", WEB, "Photo: the press photo")).toBe(
      "Photo: the press photo · 2 views · Fit",
    );
    // a monochrome display's pixels flat; nothing to say on a colour one
    const flat = opts({ realistic_lcd: false });
    expect(line("looks", flat, { ...WEB, glass: true })).toBe("Phone photo · Fit · flat LCD pixels");
    expect(line("looks", opts(), { ...WEB, glass: true })).toBe("Phone photo · Fit");
    expect(line("looks", flat)).toBe("Phone photo · Fit");
    // and how strongly they look real, where they do and it is not the display's own
    const strong = opts({ lcd_strength: 150 });
    expect(line("looks", strong, { ...WEB, glass: true })).toBe("Phone photo · Fit · LCD strength 150 %");
    expect(line("looks", { ...strong, realistic_lcd: false }, { ...WEB, glass: true })).toBe(
      "Phone photo · Fit · flat LCD pixels",
    );
    expect(line("looks", strong)).toBe("Phone photo · Fit");
    expect(line("pc")).toBe("None");
    expect(line("pc", opts({ fbus_tcp: "7000", ir_tcp: "127.0.0.1:7001", link_log: true }))).toBe(
      "FBUS cable on 7000 · infrared on 127.0.0.1:7001 · traffic logged",
    );
  });
});

describe("the sections changed from a new phone's defaults", () => {
  const changed = (o: PhoneOptions, dsp: "lle" | "hle" = "lle", host = WEB) =>
    [...changedSections(o, dsp, newDefaults(null), host)].sort();

  it("are none for the defaults, and each section that differs", () => {
    expect(changed(opts())).toEqual([]);
    expect(changed(opts({ sound: false }))).toEqual(["media"]);
    expect(changed(opts({ sim: "none", scale: 2 }))).toEqual(["looks", "sim"]);
    expect(changed(opts({ fbus_tcp: "7000" }))).toEqual(["pc"]);
    expect(changed(opts({ keep_state: false }))).toEqual(["phone"]);
    // captured sounds: changed where they differ from the host's way, not where the phone says the same
    expect(changed(opts({ keep_sounds: true }))).toEqual([]);
    expect(changed(opts({ keep_sounds: false }))).toEqual(["media"]);
    expect(changed(opts({ keep_sounds: false }), "lle", DESKTOP)).toEqual([]);
    expect(changed(opts({ realistic_lcd: false }), "lle", { ...WEB, glass: true })).toEqual(["looks"]);
    expect(changed(opts({ realistic_lcd: false }))).toEqual([]);
    expect(changed(opts({ lcd_strength: 50 }), "lle", { ...WEB, glass: true })).toEqual(["looks"]);
    expect(changed(opts({ lcd_strength: 50 }))).toEqual([]);
    expect(changed(opts({ buzzer: "softer" }), "lle", { ...WEB, buzzer: true })).toEqual(["media"]);
    expect(changed(opts({ buzzer: "softer" }))).toEqual([]);
    expect(changed(opts({ bluetooth_headset: true }), "lle", { ...WEB, bluetooth: true })).toEqual(["media"]);
    expect(changed(opts({ bluetooth_headset: true }))).toEqual([]);
    expect(changed(opts({ keep_sounds: false, sounds_kept: 50 }), "lle", DESKTOP)).toEqual([]);
    expect(changed(opts({ keep_sounds: true }), "lle", DESKTOP)).toEqual(["media"]);
    // the DSP is the Phone section's
    expect(changed(opts(), "hle")).toEqual(["phone"]);
  });

  it("count what acts only: a value another switches off, or the default under another spelling, is no change", () => {
    // the PIN without a PIN asked, the name of a cell that is off, the charge of a pinned battery, a picture unused
    expect(changed(opts({ pin: "9999", battery_percent: 10, camera_file: "a.png" }))).toEqual([]);
    expect(changed(opts({ network: false, network_name: "x" }))).toEqual(["network"]);
    expect(changed(opts({ network: false }))).toEqual(
      changed(opts({ network: false, internet_host: false, poc: false })),
    );
    // the internet through the host where the host has none, the relay where it has none
    expect(changed(opts({ internet_host: false, relay: false }), "lle", NO_HOST)).toEqual([]);
    expect(changed(opts({ relay: false }), "lle", { ...WEB, relay: false })).toEqual([]);
    // the default codec and far end named
    expect(changed(opts({ codec: "fr", far_end: "number" }))).toEqual([]);
    // frames logged without a link; the cover and the Pop-Port line of a phone without them
    expect(changed(opts({ link_log: true, cover: true, pop_port: "" }))).toEqual([]);
    expect(changed(opts({ cover: true }), "lle", { ...WEB, cover: true })).toEqual(["phone"]);
    // an accessory kept plugged in on a phone whose Pop-Port takes none; the SIM kept out where there is no card
    expect(changed(opts({ pop_port: "car-kit" }))).toEqual([]);
    expect(changed(opts({ sim: "none", sim_holder: false }))).toEqual(changed(opts({ sim: "none" })));
  });

  it("say the plugs a phone is left with, each in the section of its row", () => {
    const host = { ...WEB, popPort: true };
    const o = opts({ charger: true, sim_holder: false, pop_port: "car-kit" });
    expect(changed(o, "lle", host)).toEqual(["media", "sim"]);
    expect(sectionSummary("sim", o, "lle", host)).toBe(
      "Test SIM · SIM card removed · full battery · charger plugged in",
    );
    expect(sectionSummary("media", o, "lle", host)).toBe(
      "Sound on · car kit plugged in · microphone: ask when used · camera: ask when used",
    );
    expect(sectionSummary("phone", opts(), "lle", host)).not.toContain("Pop-Port");
    // the Pop-Port's one choice: the basic headset, the USB cable, an identified one, or the identified one where both are kept
    const media = (patch: Partial<PhoneOptions>) => sectionSummary("media", opts(patch), "lle", host).split(" · ")[1];
    expect(media({ headset: true })).toBe("headset plugged in");
    expect(media({ usb_cable: true })).toBe("USB cable plugged in");
    expect(media({ pop_port: "identified-headset" })).toBe("identified headset plugged in");
    expect(media({ headset: true, pop_port: "loopset" })).toBe("loopset plugged in");
    expect(media({})).toBe("microphone: ask when used");
  });

  it("say nothing of push to talk on a phone without the key, and count it as no change", () => {
    const host = { ...WEB, ptt: false };
    const o = opts({ poc: false });
    expect(sectionSummary("network", o, "lle", WEB)).toContain("no push-to-talk");
    expect(sectionSummary("network", o, "lle", host)).toBe("Test network · internet through ngfxe's gateway");
    expect([changed(o), changed(o, "lle", host)]).toEqual([["network"], []]);
    expect(changed(opts({ network: false, poc: false }), "lle", host)).toEqual(["network"]);
  });

  it("say nothing of a camera or of direct connections on a phone with none, and count them as no change", () => {
    const host = { ...WEB, relay: false, camera: false };
    const o = opts({ relay: false, camera: "pattern", camera_access: "deny" });
    expect(sectionSummary("media", o, "lle", WEB)).toBe("Sound on · microphone: ask when used · camera: test card");
    expect(sectionSummary("media", o, "lle", host)).toBe("Sound on · microphone: ask when used");
    expect(sectionSummary("network", o, "lle", WEB)).toContain("no direct connections");
    expect(sectionSummary("network", o, "lle", host)).not.toContain("direct connections");
    expect([changed(o), changed(o, "lle", host)]).toEqual([["media", "network"], []]);
  });

  it("say nothing of infrared on a phone with none, nor of traffic logged for it alone, and count them as no change", () => {
    const host = { ...WEB, infrared: false };
    const ir = opts({ ir_tcp: "127.0.0.1:4003", link_log: true });
    expect(sectionSummary("pc", ir, "lle", WEB)).toBe("infrared on 127.0.0.1:4003 · traffic logged");
    expect(sectionSummary("pc", ir, "lle", host)).toBe("None");
    expect([changed(ir), changed(ir, "lle", host)]).toEqual([["pc"], []]);
    const both = { ...ir, fbus_tcp: "127.0.0.1:4002" };
    expect(sectionSummary("pc", both, "lle", host)).toBe("FBUS cable on 127.0.0.1:4002 · traffic logged");
    expect(changed(both, "lle", host)).toEqual(["pc"]);
  });

  it("say a battery that stays full is full, whatever charge is kept, and count it as no change", () => {
    const host = { ...WEB, batteryCharge: false };
    const o = opts({ battery: "cell", battery_percent: 35 });
    expect(sectionSummary("sim", o, "lle", WEB)).toBe("Test SIM · battery charged to 35 %");
    expect(sectionSummary("sim", o, "lle", host)).toBe("Test SIM · full battery");
    expect([changed(o), changed(o, "lle", host)]).toEqual([["sim"], []]);
  });
});

describe("a change waiting for the restart", () => {
  it("says its row and its new value, as the open row has it", () => {
    const words = (id: string, patch: Partial<PhoneOptions> = {}, dsp: "lle" | "hle" = "lle") =>
      changeWords(id, opts(patch), dsp);
    expect(words("dsp", {}, "hle")).toBe("DSP: HLE");
    expect(words("keep_state", { keep_state: false })).toBe("Memory: not kept");
    expect(words("network", { network: false })).toBe("Network: off");
    expect(words("network_name", { network_name: "Home" })).toBe("Operator name: “Home”");
    expect(words("far_end", { far_end: "echo" })).toBe("Other side of a call: echo");
    expect(words("far_end")).toBe("Other side of a call: by number");
    expect(words("codec", { codec: "amr12.2" })).toBe("Call speech codec: AMR 12.2");
    // a PIN and its card, a charge and its battery: one change each
    expect(words("pin", { sim: "pin", pin: "4321" })).toBe(words("sim", { sim: "pin", pin: "4321" }));
    expect(words("battery_percent", { battery: "cell", battery_percent: 35 })).toBe("Battery: charged to 35 %");
    expect(words("mic_file", { mic_file: "" })).toBe("Microphone input: test sound");
    expect(words("link_log", { link_log: true })).toBe("Log their traffic: on");
    // an option these words do not know: none (the card names its row)
    expect(words("look")).toBeNull();
  });
});
