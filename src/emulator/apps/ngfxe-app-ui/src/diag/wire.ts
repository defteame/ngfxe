// SPDX-License-Identifier: MPL-2.0
// A development build's diagnostics on the wire (the gateway's `src/diag.rs`, written for the page by `gen ts` as
// `@ngfxe/core/diag.json`): each event is cleaned to its kind's fields before it is queued (a field the gateway would
// drop is never sent, a text is cut, a number kept within its bounds), and a batch holds as many queued events as fit
// the gateway's octets, oldest first. Only the collector (`./collector.ts`) uses it, never the app: nothing in `src/`
// outside this folder imports it (`./diag.test.ts`).

import contract from "@ngfxe/core/diag.json" with { type: "json" };

/** A field's spec, as the gateway reads it. */
export type FieldSpec =
  | { type: "text"; max: number }
  | { type: "whole"; max: number }
  | { type: "number"; min: number; max: number }
  | { type: "bool" }
  | { type: "pair"; max: number }
  | { type: "object"; fields: Record<string, FieldSpec> };

/** An event's kind (the gateway's list). */
export type Kind = "start" | "beat" | "error" | "phone" | "sound" | "zoom" | "bars" | "unclean";

/** An event: its kind and its fields (each cleaned to its spec). */
export interface DiagEvent {
  kind: Kind;
  [field: string]: unknown;
}

const KINDS = contract.kinds as unknown as Record<Kind, Record<string, FieldSpec>>;

/** The gateway's route for the diagnostics. */
export const DIAG_PATH: string = contract.path;
/** A batch's octets at most, and its events. */
export const OCTETS_MAX: number = contract.octets_max;
export const EVENTS_MAX: number = contract.events_max;
/** A session's id's length (hexadecimal digits). */
export const SESSION_LEN: number = contract.session_len;

/** One value cleaned to `spec`: kept (cut, rounded) or `undefined` (dropped, as the gateway would). */
function cleanField(spec: FieldSpec, v: unknown): unknown {
  switch (spec.type) {
    case "text":
      return typeof v === "string" ? v.slice(0, spec.max) : undefined;
    case "whole":
      return typeof v === "number" && Number.isInteger(v) && v >= 0 && v <= spec.max ? v : undefined;
    case "number":
      return typeof v === "number" && Number.isFinite(v) && v >= spec.min && v <= spec.max
        ? Math.round(v * 100) / 100
        : undefined;
    case "bool":
      return typeof v === "boolean" ? v : undefined;
    case "pair":
      return Array.isArray(v) &&
        v.length === 2 &&
        v.every((x) => typeof x === "number" && Number.isInteger(x) && x >= 0 && x <= spec.max)
        ? [v[0], v[1]]
        : undefined;
    case "object": {
      if (typeof v !== "object" || v === null) return undefined;
      const o = cleanFields(spec.fields, v as Record<string, unknown>);
      return Object.keys(o).length > 0 ? o : undefined;
    }
  }
}

/** An object's fields cleaned to `fields`. */
function cleanFields(fields: Record<string, FieldSpec>, o: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [name, spec] of Object.entries(fields)) {
    if (!(name in o)) continue;
    const v = cleanField(spec, o[name]);
    if (v !== undefined) out[name] = v;
  }
  return out;
}

/** An event of `kind` from `fields`, cleaned. */
export function event(kind: Kind, fields: Record<string, unknown>): DiagEvent {
  return { kind, ...cleanFields(KINDS[kind], fields) };
}

/** A text's UTF-8 octets, counted without encoding it. */
export function octets(s: string): number {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff) {
      // a surrogate pair: four octets for the two units
      n += 4;
      i++;
    } else n += 3;
  }
  return n;
}

/** A batch's text: the envelope, and as many of `queue`'s events as fit (taken off it, oldest first); null where none
 *  is queued. An event too large alone is dropped. */
export function takeBatch(session: string, seq: number, queue: DiagEvent[]): string | null {
  if (queue.length === 0) return null;
  const head = `{"wire":${String(contract.wire)},"session":"${session}","seq":${String(seq)},"events":[`;
  let text = head;
  let n = 0;
  while (queue.length > 0 && n < EVENTS_MAX) {
    const e = JSON.stringify(queue[0]);
    const next = `${text}${n > 0 ? "," : ""}${e}`;
    if (octets(next) + 2 > OCTETS_MAX) {
      if (n === 0) {
        // one event past the bound by itself: never sendable
        queue.shift();
        continue;
      }
      break;
    }
    text = next;
    n++;
    queue.shift();
  }
  return n > 0 ? `${text}]}` : null;
}

/** A session's id: random hexadecimal digits for one load of the page. */
export function sessionId(): string {
  const b = crypto.getRandomValues(new Uint8Array(SESSION_LEN / 2));
  return [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
}
