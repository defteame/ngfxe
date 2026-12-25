// SPDX-License-Identifier: MPL-2.0
// *From the phone*: the network's own numbers and addresses (the generated `operator-services.json`), in words that
// follow the phone's options, each line short enough for one line in the menu.

import { describe, expect, it } from "vitest";

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import type { Face } from "../../core/types";
import { NO_NETWORK, OPERATOR_SERVICES, serviceRows, serviceTitle, spacedNumber } from "./services";

const on = { ...DEFAULT_OPTIONS, network: true, poc: true, far_end: "" };
/** A phone with the keys `names`, with or without multimedia messages and the network's services. */
const phone = (names: string[], multimedia = true, services = false): Pick<Face, "names" | "abilities"> => ({
  names,
  abilities: {
    multimedia,
    java: true,
    browser: true,
    html: true,
    files: true,
    content: true,
    folders: true,
    camera: true,
    packet_data: true,
    battery_charge: true,
    services,
  },
});
const shown = (rows: ReturnType<typeof serviceRows>) => rows.map((r) => `${serviceTitle(r)} | ${r.what}`);

describe("what the phone can reach", () => {
  it("spaces a number to read", () => {
    expect(spacedNumber("5550100")).toBe("555 0100");
    expect(spacedNumber("+15550100")).toBe("+1 555 0100");
    expect(spacedNumber("0100")).toBe("0100");
    expect(spacedNumber("echo")).toBe("echo");
  });

  it("names the dial plan's numbers, then any number, from the network's own file", () => {
    expect(OPERATOR_SERVICES.calls).toEqual({
      echo: "5550100",
      hold: "5550102",
      mailbox: "5550103",
      busy: "5550104",
      menu: "*100#",
      answer_ms: 3000,
    });
    expect(shown(serviceRows(on, phone(["send", "end"])))).toEqual([
      "Call 555 0100 | Echo test: your voice comes back",
      "Call 555 0102 | Music on hold",
      "Call any other number | Answers in 3 s and plays a tune",
      "Message any number | Text or multimedia message: no reply",
    ]);
    expect(serviceRows({ ...on, far_end: "number" }, phone([]))).toEqual(serviceRows(on, phone([])));
  });

  it("names the voice mailbox, the busy number and the operator's menu where the network answers the phone's services", () => {
    const calls = (far_end: string) =>
      shown(serviceRows({ ...on, far_end }, phone([], true, true)).filter((r) => r.kind === "call"));
    expect(calls("")).toEqual([
      "Call 555 0100 | Echo test: your voice comes back",
      "Call 555 0102 | Music on hold",
      "Call 555 0103 | Voice mailbox for diverted calls",
      "Call 555 0104 | Always busy, for automatic redial",
      "Call any other number | Answers in 3 s and plays a tune",
      "Call *100# | The operator's menu",
    ]);
    expect(calls("idle")).toEqual([
      "Call any number | Answers in 3 s, then silence",
      "Call *100# | The operator's menu",
    ]);
  });

  it("names the messages the phone has: text alone on a phone with no multimedia messages", () => {
    const message = (multimedia: boolean) => shown(serviceRows(on, phone([], multimedia))).at(-1);
    expect([message(true), message(false)]).toEqual([
      "Message any number | Text or multimedia message: no reply",
      "Message any number | Text message: no reply",
    ]);
  });

  it("adds push to talk's test peers on a phone with its key and the service on", () => {
    expect(shown(serviceRows(on, phone(["ptt"]))).slice(4)).toEqual([
      "Talk in any group | Push to talk: the echo and talker join",
      "Talk to echo@operator | Plays your talk back 1 s later",
      "Talk to talker@operator | Talks to you 5 s after you call",
    ]);
    expect(serviceRows({ ...on, poc: false }, phone(["ptt"])).some((r) => r.kind === "ptt")).toBe(false);
  });

  it("says one thing for every call when the other side is not by number", () => {
    expect(shown(serviceRows({ ...on, far_end: "echo" }, phone([])).filter((r) => r.kind === "call"))).toEqual([
      "Call any number | Answers in 3 s, your voice comes back",
    ]);
    expect(shown(serviceRows({ ...on, far_end: "idle" }, phone([])).filter((r) => r.kind === "call"))).toEqual([
      "Call any number | Answers in 3 s, then silence",
    ]);
  });

  it("lists nothing without the network, and says how to turn it on", () => {
    expect(serviceRows({ ...on, network: false }, phone(["ptt"]))).toEqual([]);
    expect(NO_NETWORK).toContain("Emulate operator network");
  });

  it("marks only numbers and addresses as text to use as it is, and keeps every line short", () => {
    for (const far_end of ["", "echo", "idle"]) {
      for (const r of serviceRows({ ...on, far_end }, phone(["ptt"], true, true))) {
        expect(r.literal, r.to).toBe(/[\d@]/.test(r.to));
        // one line each in the menu's narrowest panel at the comfortable density
        expect(serviceTitle(r).length, r.to).toBeLessThanOrEqual(24);
        expect(r.what.length, r.what).toBeLessThanOrEqual(38);
      }
    }
  });
});
