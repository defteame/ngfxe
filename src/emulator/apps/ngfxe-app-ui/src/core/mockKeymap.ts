// SPDX-License-Identifier: MPL-2.0
// The demo core's check of a key map's text. The demo reads no key map (its keys are the web's built-in bindings,
// `WEB_DEFAULT_KEYS`; the real reader is `ngfxe_app_model::keymap`), but the editor and the store need a refused text
// to show a refusal, so it refuses a `[keys]` line naming a phone key no phone has. A line for a key the running phone
// lacks but another phone has is left out, with a note where the line is the person's own, not the built-in map's, as
// the core's reader does.

import { WEB_DEFAULT_KEYS } from "@ngfxe/core";

import type { KeymapCheck } from "./types";

/** The phone keys the demo knows another phone to have: those the web's built-in bindings press. */
const KNOWN: ReadonlySet<string> = new Set(WEB_DEFAULT_KEYS.keys.map((k) => k.target));

/** The `PC KEY = PHONE KEY` lines of a text's `[keys]`, each with its number, as written but for its spaces and its
 *  comment. */
function keyLines(text: string): { n: number; key: string; target: string }[] {
  const out: { n: number; key: string; target: string }[] = [];
  let section = "keys";
  text.split(/\r?\n/).forEach((raw, i) => {
    const line = (raw.split(";")[0] ?? "").trim();
    const head = /^\[(.*)\]$/.exec(line);
    if (head) {
      section = (head[1] ?? "").trim().toLowerCase();
      return;
    }
    const eq = line.indexOf("=");
    if (section !== "keys" || eq < 0) return;
    const target = line.slice(eq + 1).trim();
    if (target !== "") out.push({ n: i + 1, key: line.slice(0, eq).trim(), target });
  });
  return out;
}

/** A key map text as the demo checks it: each line of `[keys]` counted; where `targets` (the running phone's keys) lacks
 *  the phone key, the line is refused unless another phone has the key (`KNOWN`), and then noted unless the built-in
 *  map (`builtIn`, its text) has the same line. */
export function checkDemoKeymap(text: string, targets?: readonly string[], builtIn = ""): KeymapCheck {
  const errors: string[] = [];
  const notes: string[] = [];
  const own = new Set(keyLines(builtIn).map((l) => `${l.key} = ${l.target}`));
  let bound = 0;
  for (const { n, key, target } of keyLines(text)) {
    if (!targets || targets.includes(target)) bound++;
    else if (!KNOWN.has(target))
      errors.push(`line ${String(n)}: '${target}' is not a key of this phone (its keys: ${targets.join(" ")})`);
    else if (!own.has(`${key} = ${target}`))
      notes.push(`line ${String(n)}: '${target}' is not a key of this phone: the line is left out`);
  }
  return { errors, notes, bound };
}
