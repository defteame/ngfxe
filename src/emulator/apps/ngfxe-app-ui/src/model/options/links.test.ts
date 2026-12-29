// SPDX-License-Identifier: MPL-2.0
import { DESKTOP_CAPABILITIES, WEB_CAPABILITIES } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import type { Capability, CoreInfo, LinkStatus, LinkView } from "../../core/types";
import {
  bridgeCommand,
  browserBlocks,
  infraredNote,
  linkLine,
  pcToolsHere,
  portsFound,
  readListen,
  samePort,
  stoppedLine,
  toolSettings,
  webRequestsLine,
  writeListen,
} from "./links";

const view = (state: LinkStatus, web_requests = 0, tool_stopped = false): LinkView => ({
  state,
  web_requests,
  tool_stopped,
});

describe("the PC tools' links", () => {
  it("are spoken of where the host has them or says why not, and not in the Android app", () => {
    const info = (capabilities: readonly Capability[], unavailable: CoreInfo["unavailable"] = []) =>
      pcToolsHere({ capabilities, unavailable });
    expect([info(WEB_CAPABILITIES), info(DESKTOP_CAPABILITIES)]).toEqual([true, true]);
    // the Android app's core lists neither
    expect(info(["host_audio", "host_dsp", "image_server", "internet"])).toBe(false);
    expect(info([], [{ capability: "host_links", reason: "This site has none" }])).toBe(true);
    expect(pcToolsHere(null)).toBe(true);
  });
});

describe("a link's option", () => {
  it("reads as a port and an address, and back", () => {
    expect(readListen("6000")).toEqual({ port: 6000, addr: null });
    expect(readListen("127.0.0.1:6000")).toEqual({ port: 6000, addr: null });
    expect(readListen("localhost:6000")).toEqual({ port: 6000, addr: null });
    expect(readListen("0.0.0.0:6000")).toEqual({ port: 6000, addr: "*" });
    expect(readListen("*:6000")).toEqual({ port: 6000, addr: "*" });
    expect(readListen("192.0.2.7:6000")).toEqual({ port: 6000, addr: "192.0.2.7" });
    for (const bad of ["", "off", "70000", "6000x"]) expect(readListen(bad), bad).toBeNull();
    for (const s of ["6000", "*:6000", "192.0.2.7:6000"])
      expect(writeListen(readListen(s) ?? { port: 0, addr: "" })).toBe(s);
  });

  it("is the other link's port however each is written; any free port is nobody's", () => {
    expect(samePort("5555", "127.0.0.1:5555")).toBe(true);
    expect(samePort("*:5555", "localhost:5555")).toBe(true);
    expect(samePort("5555", "5556")).toBe(false);
    expect(samePort("", "")).toBe(false);
    expect(samePort("0", "0")).toBe(false);
  });

  it("takes the free port the link was given", () => {
    const off = view({ is: "off" });
    const at = view({ is: "listening", addr: "127.0.0.1:51234" });
    expect(portsFound({ fbus_tcp: "0", ir_tcp: "" }, { fbus: at, ir: off })).toEqual({ fbus_tcp: "51234" });
    expect(portsFound({ fbus_tcp: "6000", ir_tcp: "*:0" }, { fbus: at, ir: at })).toEqual({ ir_tcp: "*:51234" });
    expect(portsFound({ fbus_tcp: "0", ir_tcp: "" }, { fbus: view({ is: "looking" }), ir: off })).toBeNull();
  });
});

describe("what a link is doing", () => {
  it("is said in words for every state, with what to do where it did not open", () => {
    expect(linkLine("fbus", false, null)).toBeNull();
    expect(linkLine("fbus", true, null)?.text).toBe("Starts with the phone.");
    expect(linkLine("fbus", true, view({ is: "off" }))).toBeNull();
    expect(linkLine("fbus", true, view({ is: "listening", addr: "127.0.0.1:6000" }))?.text).toBe(
      "Waiting for a PC tool on 127.0.0.1:6000",
    );
    expect(
      linkLine("fbus", true, view({ is: "connected", peer: "127.0.0.1:53012", kb_in: 12, kb_out: 40 }))?.text,
    ).toBe("A PC tool is connected: 127.0.0.1:53012 · 12 KB in, 40 KB out");
    expect(linkLine("fbus", true, view({ is: "asking" }))).toMatchObject({ tone: "warning" });
    expect(linkLine("fbus", true, view({ is: "asking" }))?.retry).toBeUndefined();
    for (const is of ["denied", "unanswered", "no_bridge", "bridge_gone"] as const)
      expect(linkLine("fbus", true, view({ is })), is).toMatchObject({ retry: true });
    expect(linkLine("fbus", true, view({ is: "no_bridge" }))).toMatchObject({ bridge: true });
    expect(linkLine("fbus", true, view({ is: "denied" }))?.bridge).toBeUndefined();
    expect(linkLine("fbus", true, view({ is: "port_taken", port: 6000 }))).toEqual({
      text: "Port 6000 is in use by another program. Choose another port.",
      tone: "warning",
      retry: true,
      free: true,
    });
    expect(linkLine("fbus", true, view({ is: "pc_using" }))?.text).toBe(
      "An install has the cable. A PC tool connecting now waits.",
    );
  });

  it("asks about infrared when a tool speaks and the phone does not", () => {
    const silent = view({ is: "connected", peer: "127.0.0.1:1", kb_in: 1, kb_out: 0 });
    expect(linkLine("ir", true, silent)?.text).toBe("A PC tool connected; the phone has not answered. Is infrared on?");
    expect(linkLine("fbus", true, silent)?.text).toContain("is connected");
  });

  it("counts the browser's connections refused", () => {
    expect(webRequestsLine(null)).toBeNull();
    expect(webRequestsLine(view({ is: "off" }))).toBeNull();
    expect(webRequestsLine(view({ is: "off" }, 1))).toBe("1 connection from a browser was refused: not a PC tool.");
    expect(webRequestsLine(view({ is: "off" }, 3))).toBe("3 connections from a browser were refused: not a PC tool.");
  });
});

describe("what a person needs on their computer", () => {
  it("is one command, with the page's origin where the bridge does not know it", () => {
    expect(bridgeCommand("https://app.ngfxe.com")).toBe(String.raw`.\ngfxe bridge`);
    expect(bridgeCommand("http://127.0.0.1:8431")).toBe(String.raw`.\ngfxe bridge`);
    expect(bridgeCommand("https://phones.example")).toBe(
      String.raw`.\ngfxe bridge --allow-origin https://phones.example`,
    );
  });

  it("cannot be had in Safari over https, and can on a page served here", () => {
    expect(browserBlocks("Apple Computer, Inc.", "https:")).toContain("desktop app");
    expect(browserBlocks("Apple Computer, Inc.", "http:")).toBeNull();
    expect(browserBlocks("Google Inc.", "https:")).toBeNull();
    expect(browserBlocks("", "https:")).toBeNull();
  });

  it("is settings with the link's own port", () => {
    for (const link of ["fbus", "ir"] as const)
      for (const t of toolSettings(link, 6123)) expect(t.text, t.tool).toContain("6123");
    expect(toolSettings("fbus", 1).map((t) => t.tool)).toEqual(["gnokii", "Gammu", "ngfxe fbus"]);
  });
});

it("says that a tool stopped answering until another comes", () => {
  const listening: LinkStatus = { is: "listening", addr: "127.0.0.1:6000" };
  expect(stoppedLine(null)).toBeNull();
  expect(stoppedLine(view(listening))).toBeNull();
  expect(stoppedLine(view(listening, 0, true))).toBe("The PC tool stopped answering and was disconnected.");
});

describe("what infrared needs of the phone", () => {
  it("names the phone's own menu where it is known, and any phone's where it is not", () => {
    const by = (step: string) =>
      infraredNote([
        { via: "cable", before: [] },
        { via: "infrared", before: [step] },
      ]);
    expect(by("Turn on infrared: Menu › Connectivity › Infrared")).toBe(
      "Turn on infrared: Menu › Connectivity › Infrared. It goes off about 2 minutes after the last connection.",
    );
    // the 6600's step says its own time
    const own = "Turn on infrared: Menu › Connect. › Infrared. It goes off after a minute.";
    expect(by(own)).toBe(own);
    expect(infraredNote([])).toMatch(/^Turn on infrared, under Connectivity in the phone's menu\. /);
  });
});
