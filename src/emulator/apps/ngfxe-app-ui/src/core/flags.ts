// SPDX-License-Identifier: MPL-2.0
// The app's feature flags (`ngfxe_app_model::flags`), resolved once before the core starts into a frozen table of each
// flag's value and source; workers and the core get values, never rules. Highest first: the query
// (`?flag.<key>=<value>`, or an older alias such as `?xlat=off`), then this browser's kept overrides (`localStorage`
// `ngfxe.flags`), each only where the flag may be overridden here (the registry's `overridable` against the
// environment's `overrides`: `any` in local and dev and without an environment, `listed` in prod); then `env.json`'s
// `flags`; then the default, the fail-safe. A value the flag does not take is skipped; an unknown key is ignored. No
// flag changes what an emulated phone does: those that reach the core do so as host switches (`hostSwitches`, the
// Rust's `flags::switches`), which the session documents as not state.

import {
  FLAG_PREFIX,
  FLAGS,
  FLAGS_STORED,
  type EnvFile,
  type Flag,
  type FlagKey,
  type SecondPart,
  type SecondPlace,
} from "@ngfxe/core";
import { getJson, pageStorage } from "@ngfxe/ui-kit/storage";

/** The flags' registry (`@ngfxe/core`'s, generated from the Rust), for listing every flag (Diagnostics). */
export { FLAGS, type FlagKey };

/** A flag's value: on or off, a word or a text, a number. */
type FlagValue = boolean | string | number;

/** Where a flag's value came from. */
export type FlagSource = "default" | "env" | "browser" | "address";

/** A flag resolved. */
interface Resolved {
  readonly value: FlagValue;
  readonly source: FlagSource;
}

/** Every flag resolved, by key. */
export type Flags = Readonly<Record<FlagKey, Resolved>>;

/** The flag `key` of the registry. */
export function flagOf(key: string): Flag | undefined {
  return FLAGS.find((f) => f.key === key);
}

/** Its default (the fail-safe). */
function defaultOf(f: Flag): FlagValue {
  return f.value.default;
}

/** Whether `v` is one of `f`'s values. */
function accepts(f: Flag, v: unknown): v is FlagValue {
  switch (f.value.type) {
    case "bool":
      return typeof v === "boolean";
    case "text":
      return typeof v === "string";
    case "choice":
      return typeof v === "string" && f.value.choices.includes(v);
    case "int":
      return typeof v === "number" && Number.isInteger(v) && v >= f.value.min && v <= f.value.max;
  }
}

/** What this browser or the environment keeps for `f`: a flag that was once on or off, and has more words now, is kept
 *  as true or false still. */
function kept(f: Flag, v: unknown): unknown {
  return f.value.type === "choice" && typeof v === "boolean" ? (v ? "on" : "off") : v;
}

/** `f`'s value as the query spells it (`off`, `rounds`, `4`, a URL; a bare `?measure` is on), or undefined. */
export function parseText(f: Flag, text: string): FlagValue | undefined {
  let v: FlagValue;
  switch (f.value.type) {
    case "bool":
      if (["", "on", "true", "1"].includes(text)) v = true;
      else if (["off", "false", "0"].includes(text)) v = false;
      else return undefined;
      break;
    case "int":
      if (!/^-?\d+$/.test(text)) return undefined;
      v = Number(text);
      break;
    default:
      v = text;
  }
  return accepts(f, v) ? v : undefined;
}

/** Whether the query or this browser may override `f` where the environment allows `overrides`. */
export function overridable(f: Flag, overrides: EnvFile["overrides"]): boolean {
  return f.overridable === "anyone" || (f.overridable === "gated" && overrides === "any");
}

/** The flags resolved from the query `search`, the environment `env` (null: none) and this browser's kept overrides
 *  `stored` (null: none). */
export function resolveFlags(search: string, env: EnvFile | null, stored: Record<string, unknown> | null): Flags {
  const q = new URLSearchParams(search);
  const overrides = env?.overrides ?? "any";
  const out: Partial<Record<FlagKey, Resolved>> = {};
  for (const f of FLAGS) {
    let r: Resolved = { value: defaultOf(f), source: "default" };
    const fromEnv = kept(f, env?.flags?.[f.key]);
    if (fromEnv !== undefined && accepts(f, fromEnv)) r = { value: fromEnv, source: "env" };
    if (overridable(f, overrides)) {
      const own = kept(f, stored?.[f.key]);
      if (own !== undefined && accepts(f, own)) r = { value: own, source: "browser" };
      for (const name of [f.alias, FLAG_PREFIX + f.key]) {
        const text = name === undefined ? null : q.get(name);
        const v = text === null ? undefined : parseText(f, text);
        if (v !== undefined) r = { value: v, source: "address" };
      }
    }
    out[f.key as FlagKey] = Object.freeze(r);
  }
  // every key of FLAGS is set above
  return Object.freeze(out as Flags);
}

/** This browser's kept overrides (null: none, or storage refused). */
export function readStored(): Record<string, unknown> | null {
  const v = getJson(FLAGS_STORED);
  return typeof v === "object" && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
}

/** Forgets this browser's kept overrides (the next load reads none). */
export function clearStored(): void {
  pageStorage.remove(FLAGS_STORED);
}

/** Whether the Bool flag `key` is on. */
export function flagOn(flags: Flags, key: FlagKey): boolean {
  return flags[key].value === true;
}

/** Whether a person switched the flag `key` on, or to a word other than `off`, in the query or in this browser. */
export function asked(flags: Flags, key: FlagKey): boolean {
  const { value, source } = flags[key];
  return value !== false && value !== "off" && (source === "address" || source === "browser");
}

/** Whether a person asked for a second core by name: `?secondcore=1` asks for none, as `off` does. */
export function secondCoreAsked(flags: Flags): boolean {
  return asked(flags, "core.second") && flags["core.second"].value !== "1";
}

/** Which processors of the phone may run on a second worker (`CoreOptions.secondCore`): as the flag was set; where
 *  nobody set it, as the browser is. In a computer's Chromium, yes, where the computer has processors enough for the
 *  phone's family (`@ngfxe/core`'s `Family.leastCores`). In Chromium on Android, and in the `other` places (Safari,
 *  Firefox on a computer, every browser on an iPhone or iPad), the family says (`Family.secondIn`, with what has been
 *  run where). In any other browser no phone has been run that way: it runs in the core's worker, and
 *  `?secondcore=on` tries it, on any computer. `?secondcore=1`, `2` or `3` fixes how many threads the phone has. */
export function secondCoreOn(
  flags: Flags,
  chromium: boolean,
  android: boolean,
  other: Exclude<SecondPlace, "chromium" | "android"> | null,
): boolean | SecondPart | SecondPlace | 1 | 2 | 3 {
  const { value, source } = flags["core.second"];
  if (value === "modem" || value === "engine") return value;
  if (value === "1" || value === "2" || value === "3") return value === "1" ? 1 : value === "2" ? 2 : 3;
  if (source !== "default" || value !== "on") return value === "on";
  if (chromium) return android ? "android" : "chromium";
  return other ?? "other";
}

/** The text or word of the flag `key` (empty for another type). */
export function flagText(flags: Flags, key: FlagKey): string {
  const v = flags[key].value;
  return typeof v === "string" ? v : "";
}

/** Whether a flag's value came from the query or this browser. */
export function overridden(flags: Flags): boolean {
  return Object.values(flags).some((r: Resolved) => r.source === "address" || r.source === "browser");
}

/** The core's host switches the flags make (the Rust's `ngfxe_app_model::flags::switches`): LLE mode's translator off,
 *  the node's speed switches in the registry's order, and the host's log switches switched on (`hello`'s `log`, never
 *  the session's). */
export function hostSwitches(flags: Flags): { xlat?: false; speed: { name: string; on: boolean }[]; log: string[] } {
  const out: { xlat?: false; speed: { name: string; on: boolean }[]; log: string[] } = { speed: [], log: [] };
  for (const f of FLAGS) {
    const v = flags[f.key as FlagKey].value;
    if (f.carrier === "xlat" && v === false) out.xlat = false;
    if (f.carrier === "speed" && f.switch !== undefined) {
      if (v === true) out.speed.push({ name: f.switch, on: true });
      if (v === "on" || v === "off") out.speed.push({ name: f.switch, on: v === "on" });
    }
    if (f.carrier === "log" && f.switch !== undefined && v === true) out.log.push(f.switch);
  }
  return out;
}

/** The page's environment and flags, fixed for its life (`setPage` at its start; before that, none and the
 *  defaults). */
let page: { env: EnvFile | null; flags: Flags } | null = null;

/** Sets the page's environment and flags (its entry, once). */
export function setPage(env: EnvFile | null, flags: Flags): void {
  page = { env, flags };
}

/** The page's flags. */
export function pageFlags(): Flags {
  page ??= { env: null, flags: resolveFlags("", null, null) };
  return page.flags;
}

/** The page's environment (null: none). */
export function pageEnv(): EnvFile | null {
  return page?.env ?? null;
}

/** Whether a phone's internet goes through ngfxe's server: the page's environment names its relay (a browser's page;
 *  the desktop app's phones use this computer's connection). */
export function internetViaServer(): boolean {
  return pageEnv()?.internet != null;
}
