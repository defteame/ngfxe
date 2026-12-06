// SPDX-License-Identifier: MPL-2.0
// The demo core's check of a key map's text. The demo reads no key map (its keys are the web's built-in bindings,
// `WEB_DEFAULT_KEYS`; the real reader is `ngfxe_app_model::keymap`), but the editor and the store need a refused text
// to show a refusal, so it refuses a `[keys]` line naming a phone key no phone has. A line for a key the running phone
// lacks but another phone has is left out with a note, as the core's reader does.

import { WEB_DEFAULT_KEYS } from "@ngfxe/core";

import type { KeymapCheck } from "./types";

/** The phone keys the demo knows another phone to have: those the web's built-in bindings press. */
const KNOWN: ReadonlySet<string> = new Set(WEB_DEFAULT_KEYS.keys.map((k) => k.target));

/** A key map text as the demo checks it: each `PC KEY = PHONE KEY` line of `[keys]` counted; where `targets` (the
 *  running phone's keys) lacks the phone key, a note when another phone has it (`KNOWN`), else refused. */
export function checkDemoKeymap(text: string, targets?: readonly string[]): KeymapCheck {
  const errors: string[] = [];
  const notes: string[] = [];
  let bound = 0;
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
    if (target === "") return;
    if (targets && !targets.includes(target)) {
      if (KNOWN.has(target)) {
        notes.push(`line ${i + 1}: '${target}' is not a key of this phone: the line is left out`);
      } else {
        errors.push(`line ${i + 1}: '${target}' is not a key of this phone (its keys: ${targets.join(" ")})`);
      }
      return;
    }
    bound++;
  });
  return { errors, notes, bound };
}
