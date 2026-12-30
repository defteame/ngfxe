// SPDX-License-Identifier: MPL-2.0
// *From the phone*: the network's own numbers and addresses (the generated `operator-services.json`), in words that
// follow the phone's options, each line short enough for one line in the menu.

import { describe, expect, it } from "vitest";

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import type { Face } from "../../core/types";
import { NO_NETWORK, OPERATOR_SERVICES, serviceRows, serviceTitle, spacedNumber } from "./services";

const on = { ...DEFAULT_OPTIONS, network: true, poc: true, far_end: "" };
/** A phone with the keys `names`, with or without multimedia messages, an e-mail program and a streaming player. */
const phone = (
  names: string[],
  multimedia = true,
  mail: Face["abilities"]["mail"] = "no",
  stream: Face["abilities"]["stream"] = "no",
): Pick<Face, "names" | "abilities" | "upload_menu"> => ({
  names,
  abilities: {
    multimedia,
    java: true,
    browser: true,
    html: true,
    pages_end_browser: false,
    pages_slow: false,
    long_start_s: null,
    files: true,
    lists: { contacts: true, messages: true, calendar: true, calls: true },
    content: true,
    folders: true,
    camera: true,
    infrared: true,
    packet_data: true,
    battery_charge: true,
    mail,
    stream,
    sync: "no",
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
      "Call 555 0103 | Voice mailbox for diverted calls",
      "Call 555 0104 | Always busy, for automatic redial",
      "Call any other number | Answers in 3 s and plays a tune",
      "Call *100# | The operator's menu",
      "Message any number | Text or multimedia message: no reply",
    ]);
    expect(serviceRows({ ...on, far_end: "number" }, phone([]))).toEqual(serviceRows(on, phone([])));
  });

  it("names the messages the phone has: text alone on a phone with no multimedia messages", () => {
    const message = (multimedia: boolean) => shown(serviceRows(on, phone([], multimedia))).at(-1);
    expect([message(true), message(false)]).toEqual([
      "Message any number | Text or multimedia message: no reply",
      "Message any number | Text message: no reply",
    ]);
  });

  it("adds e-mail on a phone with a program for it, before push to talk", () => {
    const rows = shown(serviceRows(on, phone(["ptt"], true, "sent")));
    expect(rows.slice(6, 9)).toEqual([
      "Message any number | Text or multimedia message: no reply",
      "E-mail any address | Kept under Sent e-mail: no reply",
      "Talk in any group | Push to talk: the echo and talker join",
    ]);
  });

  it("adds the streaming test on a phone with a player for it, and what to do first where it takes no settings", () => {
    expect(OPERATOR_SERVICES.stream).toEqual({ link: "Streaming test" });
    const of = (stream: Face["abilities"]["stream"], menu: Pick<Face, "stream_menu"> = {}) =>
      serviceRows(on, { ...phone(["ptt"], true, "sent", stream), ...menu }).filter((r) => r.kind === "stream");
    expect(of("no")).toEqual([]);
    expect(shown(of("sent"))).toEqual(["Play Streaming test | Link on the operator's home page"]);
    expect(of("sent")[0]?.first).toBeUndefined();
    const chosen = of("typed", { stream_menu: "Player › Settings › Network" });
    expect(shown(chosen)).toEqual(shown(of("sent")));
    expect(chosen[0]?.first).toBe("First choose the access point: Player\u00a0› Settings\u00a0› Network.");
    const kinds = serviceRows(on, phone(["ptt"], true, "sent", "sent")).map((r) => r.kind);
    expect(kinds.indexOf("stream")).toBe(kinds.indexOf("mail") + 1);
  });

  it("adds the picture server on a phone that uploads pictures, after e-mail, and what to do first", () => {
    const uploads = { ...phone(["ptt"], true, "sent", "sent"), upload_menu: "Gallery › Options › Uploader" };
    const rows = serviceRows(on, uploads);
    const row = rows.find((r) => r.kind === "upload");
    expect(row).toEqual({
      kind: "upload",
      verb: "Upload to",
      to: "http://pictures.operator",
      literal: true,
      what: "Pictures arrive under “Received from the phone”",
      first:
        "Add this address on the phone first: Gallery\u00a0› Options\u00a0› Uploader. Any user name and password will do.",
    });
    const kinds = rows.map((r) => r.kind);
    expect(kinds.slice(kinds.indexOf("mail"), kinds.indexOf("mail") + 3)).toEqual(["mail", "upload", "stream"]);
    expect(serviceRows(on, phone(["ptt"], true, "sent", "sent")).some((r) => r.kind === "upload")).toBe(false);
    expect(serviceRows({ ...on, network: false }, uploads)).toEqual([]);
  });

  it("adds push to talk's test peers on a phone with its key and the service on", () => {
    expect(shown(serviceRows(on, phone(["ptt"]))).slice(7)).toEqual([
      "Talk in any group | Push to talk: the echo and talker join",
      "Talk to echo@operator | Plays your talk back 1 s later",
      "Talk to talker@operator | Talks to you 5 s after you call",
    ]);
    expect(serviceRows({ ...on, poc: false }, phone(["ptt"])).some((r) => r.kind === "ptt")).toBe(false);
  });

  it("says one thing for every call when the other side is not by number", () => {
    expect(shown(serviceRows({ ...on, far_end: "echo" }, phone([])).filter((r) => r.kind === "call"))).toEqual([
      "Call any number | Answers in 3 s, your voice comes back",
      "Call *100# | The operator's menu",
    ]);
    expect(shown(serviceRows({ ...on, far_end: "idle" }, phone([])).filter((r) => r.kind === "call"))).toEqual([
      "Call any number | Answers in 3 s, then silence",
      "Call *100# | The operator's menu",
    ]);
  });

  it("lists nothing without the network, and says how to turn it on", () => {
    expect(serviceRows({ ...on, network: false }, phone(["ptt"]))).toEqual([]);
    expect(NO_NETWORK).toContain("Emulate operator network");
  });

  it("marks only numbers and addresses as text to use as it is, and keeps every line short", () => {
    for (const far_end of ["", "echo", "idle"]) {
      for (const r of serviceRows({ ...on, far_end }, phone(["ptt"], true, "sent", "typed"))) {
        expect(r.literal, r.to).toBe(/[\d@]/.test(r.to));
        // one line each in the menu's narrowest panel at the comfortable density
        expect(serviceTitle(r).length, r.to).toBeLessThanOrEqual(24);
        expect(r.what.length, r.what).toBeLessThanOrEqual(38);
      }
    }
  });
});
