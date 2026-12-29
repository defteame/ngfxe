// SPDX-License-Identifier: MPL-2.0
// The phone's calls as the network sees them (`ngfxe_app_proto::status`): the one it speaks on and one beside it, their
// words, and what the items that hang up say. A far end is named by its number, so with two calls it is plain whose
// call ends.

import type { CallView } from "../../core/types";
import type { SteadyStatus } from "./pulse";

export interface PhoneCall {
  call: Exclude<CallView, "none">;
  /** The other party's number; empty: none known. */
  peer: string;
}

/** The phone's calls: the one it speaks on first. */
export function callsOf(s: SteadyStatus): PhoneCall[] {
  const calls: PhoneCall[] = [];
  if (s.call !== "none") calls.push({ call: s.call, peer: s.call_peer });
  if (s.other_call !== "none") calls.push({ call: s.other_call, peer: s.other_call_peer });
  return calls;
}

/** A call in words; `beside` another one a caller that rings is waiting. */
export function callWords({ call, peer }: PhoneCall, beside: boolean): string {
  switch (call) {
    case "ringing":
      return `${beside ? "Waiting" : "Ringing"}: ${peer}`;
    case "calling":
      return `Calling ${peer}`;
    case "active":
      return `In a call with ${peer}`;
    case "held":
      return `On hold: ${peer}`;
    case "clearing":
      return "Clearing";
  }
}

/** Whether `text` is the core's *Call from …* of a caller that the phone rings for: its display says who calls. */
export const ringsFor = (s: SteadyStatus, text: string): boolean =>
  callsOf(s).some((c) => c.call === "ringing" && c.peer !== "" && text.startsWith(`Call from ${c.peer}`));

/** Why the item that hangs up is off. */
export const NO_CALL = "No call";

/** An item that hangs up: its words, the number its command names, and whether the shortcut (no number) ends this one. */
export interface HangUp {
  words: string;
  from: string;
  first: boolean;
  /** Why it is off; none: it hangs up. */
  off?: string;
}

/** The items that hang up: one a call, by its far end's number; with no call the one item, off, saying so. */
export function hangUps(s: SteadyStatus): HangUp[] {
  const calls = callsOf(s).filter((c) => c.call !== "clearing");
  // the network's own choice of two (`Vnet::call_hangup`): a call not through yet, else the one the phone speaks on
  const other = calls[1]?.call;
  const first = other === "ringing" || other === "calling" ? 1 : 0;
  if (calls.length === 0) return [{ words: "The caller hangs up", from: "", first: true, off: NO_CALL }];
  return calls.map((c, i) => ({
    words: c.peer === "" ? "The caller hangs up" : `${c.peer} hangs up`,
    from: c.peer,
    first: i === first,
  }));
}

/** The number *Incoming call* proposes: the usual one, or the next where a call has it already, so two callers differ. */
export function nextCaller(s: SteadyStatus | null): string {
  const peers = s === null ? [] : callsOf(s).map((c) => c.peer);
  return ["+15550123", "+15550124", "+15550125"].find((n) => !peers.includes(n)) ?? "+15550123";
}
