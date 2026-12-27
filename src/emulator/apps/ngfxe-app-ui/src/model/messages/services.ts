// SPDX-License-Identifier: MPL-2.0
// What a person can reach from the phone on the emulated operator network, in the page's words (the running phone's
// Actions, *From the phone*): a row each, what to do and where ("Call 555 0100"), and what happens, in a line short
// enough to stand on one line in the menu at every density. The numbers, the addresses and the waits are the network's
// own (`@ngfxe/core/operator-services.json`, written by `cargo xtask gen ts` from ngfxe-vnet's dial plan and default
// cell and ngfxe-ipnet's push-to-talk service, home page and picture server); only the words are the page's.

import services from "@ngfxe/core/operator-services.json" with { type: "json" };

import type { Face, PhoneOptions } from "../../core/types";
import { FROM_THE_PHONE } from "../content/came";
import { pttOn } from "../options/internet";
import { hasMail } from "./mail";

/** The network's numbers and addresses, as generated. */
export const OPERATOR_SERVICES = services;

/** The group's title. */
export const SERVICES_TITLE = "From the phone";

/** Said where the list would stand when the phone has no network. */
export const NO_NETWORK =
  "No network. Turn on Emulate operator network (Configuration › Network and internet), then restart the phone.";

/** A way in the phone's menus, which breaks after a ›, never before it. */
const inMenus = (way: string) => way.replaceAll(" ›", "\u00a0›");

/** What a person does first where the phone's streaming player takes no access point from the operator: the way to it in
 *  the phone's menus (`stream_menu`). */
function chooseFirst(way: string): string {
  return `First choose the access point: ${inMenus(way)}.`;
}

/** What a person does first where the phone uploads pictures: the server's address goes into its uploader's settings
 *  (`upload_menu`), and the server takes any user name and password. */
function addFirst(way: string): string {
  return `Add this address on the phone first: ${inMenus(way)}. Any user name and password will do.`;
}

/** One thing to reach: its kind (the row's icon), what to do (`verb`) and where (`to`: a number or an address, `literal`;
 *  or words for any), what happens, and what to do first where there is something (`first`, a sentence). */
export interface ServiceRow {
  kind: "call" | "message" | "mail" | "upload" | "stream" | "ptt";
  verb: string;
  to: string;
  literal: boolean;
  what: string;
  first?: string;
}

/** A row's title: what to do and where (`Call 555 0100`). */
export function serviceTitle(r: ServiceRow): string {
  return `${r.verb} ${r.to}`;
}

/** A number spaced to read: the last four digits apart, then three (`5550100` → `555 0100`, `+15550100` →
 *  `+1 555 0100`). */
export function spacedNumber(n: string): string {
  const m = /^(\+?\d*?)(\d{3})?(\d{4})$/.exec(n);
  if (!m) return n;
  return [m[1], m[2], m[3]].filter((p) => p !== undefined && p !== "").join(" ");
}

/** Milliseconds as whole or tenths of seconds (`3000` → `3 s`). */
function seconds(ms: number): string {
  return `${String(Math.round(ms / 100) / 10)} s`;
}

/** A call's row. */
function call(to: string, literal: boolean, what: string): ServiceRow {
  return { kind: "call", verb: "Call", to, literal, what };
}

/** What a call answers with, by the phone's *Other side of a call* (`far_end`): the dial plan's numbers when it goes
 *  by the number (the default), the voice mailbox and the busy number among them, else one row for any number. */
function callRows(farEnd: string): ServiceRow[] {
  const { echo, hold, mailbox, busy, answer_ms } = services.calls;
  const answers = `Answers in ${seconds(answer_ms)}`;
  switch (farEnd) {
    case "":
    case "number":
      return [
        call(spacedNumber(echo), true, "Echo test: your voice comes back"),
        call(spacedNumber(hold), true, "Music on hold"),
        call(spacedNumber(mailbox), true, "Voice mailbox for diverted calls"),
        call(spacedNumber(busy), true, "Always busy, for automatic redial"),
        call("any other number", false, `${answers} and plays a tune`),
      ];
    case "echo":
      return [call("any number", false, `${answers}, your voice comes back`)];
    case "idle":
      return [call("any number", false, `${answers}, then silence`)];
    default:
      return [call("any number", false, answers)];
  }
}

/** What the phone can reach, in order: calls, messages of the kinds the phone has, then e-mail, the picture server, a
 *  stream and push to talk where the phone has them. None without the network. */
export function serviceRows(
  o: Pick<PhoneOptions, "network" | "poc" | "far_end">,
  face: Pick<Face, "names" | "abilities" | "stream_menu" | "upload_menu">,
): ServiceRow[] {
  if (!o.network) return [];
  const rows: ServiceRow[] = [
    ...callRows(o.far_end),
    call(services.calls.menu, true, "The operator's menu"),
    {
      kind: "message",
      verb: "Message",
      to: "any number",
      literal: false,
      what: face.abilities.multimedia ? "Text or multimedia message: no reply" : "Text message: no reply",
    },
  ];
  if (hasMail(face)) {
    const what = "Kept under Sent e-mail: no reply";
    rows.push({ kind: "mail", verb: "E-mail", to: "any address", literal: false, what });
  }
  if (face.upload_menu !== undefined) {
    rows.push({
      kind: "upload",
      verb: "Upload to",
      to: services.pictures.url,
      literal: true,
      what: `Pictures arrive under “${FROM_THE_PHONE}”`,
      first: addFirst(face.upload_menu),
    });
  }
  if (face.abilities.stream !== "no") {
    const what = "Link on the operator's home page";
    const way = face.stream_menu;
    rows.push({
      kind: "stream",
      verb: "Play",
      to: services.stream.link,
      literal: false,
      what,
      ...(way === undefined ? {} : { first: chooseFirst(way) }),
    });
  }
  if (pttOn(face.names, o)) {
    const { domain, echo, echo_ms, talker, talker_ms } = services.ptt;
    rows.push(
      { kind: "ptt", verb: "Talk in", to: "any group", literal: false, what: "Push to talk: the echo and talker join" },
      {
        kind: "ptt",
        verb: "Talk to",
        to: `${echo}@${domain}`,
        literal: true,
        what: `Plays your talk back ${seconds(echo_ms)} later`,
      },
      {
        kind: "ptt",
        verb: "Talk to",
        to: `${talker}@${domain}`,
        literal: true,
        what: `Talks to you ${seconds(talker_ms)} after you call`,
      },
    );
  }
  return rows;
}
