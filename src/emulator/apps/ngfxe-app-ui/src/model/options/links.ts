// SPDX-License-Identifier: MPL-2.0
// The PC tools' links as the page shows them: where each listens (a switch and a port, from the option's text), what it
// is doing in words (`linkLine`), how to start `ngfxe bridge` (`bridgeHow`), and the settings to copy into a PC tool
// (`toolSettings`). Every word a person reads about a link is here.

import type { SendWay } from "@ngfxe/core";

import type { CoreInfo, LinkStatus, LinksView, LinkView, PhoneOptions } from "../../core/types";

/** A link's option read: its port, and the address it listens on where that is not this computer alone. */
export interface Listen {
  port: number;
  /** `*` (every network this computer is on) or another address of its own; null: this computer alone. */
  addr: string | null;
}

/** The port each link is given when it is first turned on. */
export const FIRST_PORT = { fbus: 6000, ir: 6001 } as const;

const LOOPBACK = new Set(["localhost", "127.0.0.1"]);

/** The option's text read (`6000`, `127.0.0.1:6000`, `*:6000`); null: off, or not an address. */
export function readListen(spec: string): Listen | null {
  const at = spec.lastIndexOf(":");
  const port = at < 0 ? spec : spec.slice(at + 1);
  if (!/^[0-9]{1,5}$/.test(port) || Number(port) > 65535) return null;
  const addr = at < 0 ? null : spec.slice(0, at);
  return { port: Number(port), addr: addr === null || LOOPBACK.has(addr) ? null : addr === "0.0.0.0" ? "*" : addr };
}

export function writeListen(l: Listen): string {
  return l.addr === null ? String(l.port) : `${l.addr}:${l.port}`;
}

/** Whether two links would want the same port, however each is written. */
export function samePort(a: string, b: string): boolean {
  const x = readListen(a);
  const y = readListen(b);
  return x !== null && y !== null && x.port !== 0 && x.port === y.port;
}

/** The ports the links that asked for any free one were given (port 0 in the options), once they listen; null: none. */
export function portsFound(
  o: Pick<PhoneOptions, "fbus_tcp" | "ir_tcp">,
  links: LinksView,
): Partial<Pick<PhoneOptions, "fbus_tcp" | "ir_tcp">> | null {
  const one = (spec: string, state: LinkStatus): string | null => {
    const want = readListen(spec);
    const got = want?.port === 0 && state.is === "listening" ? readListen(state.addr) : null;
    return want === null || got === null ? null : writeListen({ port: got.port, addr: want.addr });
  };
  const fbus = one(o.fbus_tcp, links.fbus.state);
  const ir = one(o.ir_tcp, links.ir.state);
  if (fbus === null && ir === null) return null;
  return { ...(fbus === null ? {} : { fbus_tcp: fbus }), ...(ir === null ? {} : { ir_tcp: ir }) };
}

/** How a link's line is to be read. */
type Tone = "muted" | "good" | "warning";

export interface LinkLine {
  text: string;
  tone: Tone;
  /** *Try again* opens the link again. */
  retry?: boolean;
  /** *Use a free port* takes one that nothing has. */
  free?: boolean;
  /** How to start the bridge is shown under it. */
  bridge?: boolean;
}

/** What a link is doing, in words; null: nothing to say (it is off). `phone`: the running phone's, else a phone that is
 *  not running. */
export function linkLine(link: "fbus" | "ir", on: boolean, view: LinkView | null): LinkLine | null {
  if (view === null) return on ? { text: "Starts with the phone.", tone: "muted" } : null;
  const s: LinkStatus = view.state;
  switch (s.is) {
    case "off":
    case "missing":
      return null;
    case "looking":
      return { text: "Looking for ngfxe bridge on this computer…", tone: "muted" };
    case "asking":
      return {
        text: "The browser is asking whether this site may reach other apps on this device. Choose Allow.",
        tone: "warning",
      };
    case "denied":
      return {
        text:
          "The browser does not let this site reach other apps on this device. Allow it in the site's settings (the " +
          "button beside the address), then try again.",
        tone: "warning",
        retry: true,
      };
    case "unanswered":
      return {
        text: "The browser's question was not answered. Choose Allow if it still shows, or try again.",
        tone: "warning",
        retry: true,
      };
    case "no_bridge":
      return {
        text: "ngfxe bridge is not running on this computer. Start it, then try again.",
        tone: "warning",
        retry: true,
        bridge: true,
      };
    case "bridge_gone":
      return { text: "The bridge stopped. The link is closed.", tone: "warning", retry: true, bridge: true };
    case "listening":
      return { text: `Waiting for a PC tool on ${s.addr}`, tone: "muted" };
    case "connected":
      if (link === "ir" && s.kb_in > 0 && s.kb_out === 0)
        return { text: "A PC tool connected; the phone has not answered. Is infrared on?", tone: "warning" };
      return {
        text: `A PC tool is connected: ${s.peer} · ${s.kb_in} KB in, ${s.kb_out} KB out`,
        tone: "good",
      };
    case "pc_using":
      return { text: "An install has the cable. A PC tool connecting now waits.", tone: "muted" };
    case "port_taken":
      return {
        text: `Port ${s.port} is in use by another program. Choose another port.`,
        tone: "warning",
        retry: true,
        free: true,
      };
    case "port_shared":
      return {
        text: `Port ${s.port} is used by a phone in another tab. Choose another port.`,
        tone: "warning",
        retry: true,
        free: true,
      };
    case "failed":
      return { text: `The link did not open: ${s.why}`, tone: "warning", retry: true };
  }
}

/** Connections a browser made, refused: a page tried to reach the phone; null: none. */
export function webRequestsLine(view: LinkView | null): string | null {
  const n = view?.web_requests ?? 0;
  if (n === 0) return null;
  return n === 1
    ? "1 connection from a browser was refused: not a PC tool."
    : `${n} connections from a browser were refused: not a PC tool.`;
}

/** The last PC tool was let go and none has come since; null: nothing to say. */
export function stoppedLine(view: LinkView | null): string | null {
  return view?.tool_stopped === true ? "The PC tool stopped answering and was disconnected." : null;
}

/** Where the emulator's download is, which holds `ngfxe bridge`. */
export const DOWNLOAD = "https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-windows-x64-portable.zip";

/** The pages `ngfxe bridge` serves without being told to (`ngfxe_site_policy`: the hosted app and the preview). */
const BRIDGE_SERVES = new Set(["https://app.ngfxe.com", "http://127.0.0.1:8431"]);

/** The command that starts the bridge for a page of `origin`, in the folder the download was unzipped to: PowerShell and
 *  the command prompt both take it. */
export function bridgeCommand(origin: string): string {
  const run = String.raw`.\ngfxe bridge`;
  return BRIDGE_SERVES.has(origin) ? run : `${run} --allow-origin ${origin}`;
}

/** Why a page cannot have PC tools in this browser, or null: an https page in Safari, whatever the device, may not reach
 *  `ngfxe bridge` (it blocks `ws://` there and asks no one). */
export function browserBlocks(vendor: string, protocol: string): string | null {
  return protocol === "https:" && vendor.startsWith("Apple")
    ? "Safari does not let a site reach other apps on this device. Use ngfxe's desktop app for PC tools."
    : null;
}

/** Whether the page speaks of the PC tools' links at all: the host has them (`host_links`) or says why it has none. The
 *  Android app does neither. */
export function pcToolsHere(info: Pick<CoreInfo, "capabilities" | "unavailable"> | null): boolean {
  if (info === null) return true;
  return info.capabilities.includes("host_links") || info.unavailable.some((u) => u.capability === "host_links");
}

export interface ToolSettings {
  /** The tool, for its button. */
  tool: string;
  text: string;
}

/** The settings to copy into a PC tool for `link` on `port`. `HOST` stands for where the tool finds this computer:
 *  127.0.0.1 beside it, host.docker.internal from Docker. */
export function toolSettings(link: "fbus" | "ir", port: number): ToolSettings[] {
  if (link === "ir")
    return [
      {
        tool: "Gammu",
        text: [
          // eslint-disable-next-line no-restricted-syntax -- a command to run in a terminal, not words about the page
          `# first: ngfxe irda gateway --phonet 6101 --tcp ${port}`, // not-a-model-name: a port
          "[gammu]",
          "device = socat - TCP:127.0.0.1:6101", // not-a-model-name: a port
          "connection = proxyphonet",
        ].join("\n"),
      },
      { tool: "ngfxe irda", text: `ngfxe irda send --tcp ${port} card.vcf` },
    ];
  return [
    {
      tool: "gnokii",
      text: ["[global]", `port = 127.0.0.1:${port}`, "model = 6510", "connection = tcp"].join("\n"), // not-a-model-name: gnokii's driver
    },
    {
      tool: "Gammu",
      text: [
        `# first: socat pty,link=/tmp/phone,raw,echo=0 tcp:127.0.0.1:${port} &`,
        "[gammu]",
        "device = /tmp/phone",
        "connection = fbus",
      ].join("\n"),
    },
    { tool: "ngfxe fbus", text: `ngfxe fbus identify --tcp ${port}` },
  ];
}

/** Under the settings: where the tools run. */
export const TOOLS_WHERE =
  "gnokii and Gammu have no TCP connection on Windows. Run them in Docker, with host.docker.internal in place of " +
  "127.0.0.1, or in WSL with mirrored networking.";

/** What infrared needs of the phone: its own menu's way where it is known (`ways`, the running phone's), else words for
 *  any phone. A step that ends as a sentence has said itself when infrared goes off. */
export function infraredNote(ways: readonly SendWay[]): string {
  const own = ways.find((w) => w.via === "infrared")?.before[0];
  const first = own ?? "Turn on infrared, under Connectivity in the phone's menu";
  return first.endsWith(".") ? first : `${first}. It goes off about 2 minutes after the last connection.`;
}
