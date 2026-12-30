// SPDX-License-Identifier: MPL-2.0
// The settings the operator can send again: none to a phone without packet data.

import { describe, expect, it } from "vitest";

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import type { Face } from "../../core/types";
import { settingsOffered } from "./internet";

const on = { ...DEFAULT_OPTIONS, network: true, poc: true };
const phone = (
  names: string[],
  packet_data: boolean,
  multimedia = true,
  mail: Face["abilities"]["mail"] = "no",
  sync: Face["abilities"]["sync"] = "no",
): Pick<Face, "names" | "abilities"> => ({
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
    packet_data,
    battery_charge: true,
    mail,
    stream: "no",
    sync,
  },
});

describe("the settings offered", () => {
  it("the internet's, the multimedia messages', push to talk's and all, as the phone has them", () => {
    expect(settingsOffered(phone(["send", "ptt"], true), on)).toEqual(["internet", "mms", "ptt", "all"]);
    expect(settingsOffered(phone(["send"], true, false), on)).toEqual(["internet"]);
  });

  it("the e-mail program's to a phone that takes them, not to one they are typed into", () => {
    expect(settingsOffered(phone(["send"], true, true, "sent"), on)).toEqual(["internet", "mms", "mail", "all"]);
    expect(settingsOffered(phone(["send"], true, true, "typed"), on)).toEqual(["internet", "mms", "all"]);
  });

  it("the Sync program's after them", () => {
    const all = settingsOffered(phone(["send"], true, true, "sent", "sent"), on);
    expect(all).toEqual(["internet", "mms", "mail", "sync", "all"]);
  });

  it("none to a phone without packet data", () => {
    expect(settingsOffered(phone(["send", "end"], false, false), on)).toEqual([]);
  });
});
