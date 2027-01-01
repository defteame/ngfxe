// SPDX-License-Identifier: MPL-2.0
// About's facts: the core's machine text read as sections of pairs for a definition list, and a phone folder's place.

import { dashes } from "../../shared/lib/text";

/** About's facts as sections of pairs (a definition list, each value wrapping on its own): a line without an indent
 *  heads a section, ` name value` is a pair, a deeper line continues the value. Names in sentence case (the core writes
 *  them in lower case). */
export function aboutFacts(text: string): { title: string; rows: [string, string][] }[] {
  const out: { title: string; rows: [string, string][] }[] = [];
  for (const line of text.split("\n")) {
    if (line.trim() === "") continue;
    const pair = /^ {1,4}(\S.*?)\s{2,}(\S.*)$/.exec(line);
    const last = out.at(-1);
    if (!/^\s/.test(line)) out.push({ title: line.trim(), rows: [] });
    else if (pair && last) last.rows.push([sentence(pair[1] ?? ""), dashes(pair[2] ?? "")]);
    else if (last && last.rows.length > 0) {
      const row = last.rows.at(-1);
      if (row) row[1] = `${row[1]} ${dashes(line.trim())}`;
    } else if (last) last.rows.push(["", line.trim()]);
  }
  return out;
}

/** A name with a capital first letter ("board" → "Board"; "DSP" kept). */
function sentence(name: string): string {
  return name.charAt(0).toUpperCase() + name.slice(1);
}

/** A phone's folder as a path line shows it: what holds it, then its path ("this browser's phones/…" on the web, the
 *  folder's own path on the desktop; on Android, where nobody can go by the app's own paths, the way in the Files
 *  app). */
export function folderPlace(folder: string): { lead?: string; path: string } {
  const browser = /^this browser's (.+)$/.exec(folder);
  if (browser) return { lead: "In this browser:", path: browser[1] ?? "" };
  const android = /^\/data\/.+\/files\/data\/phones\/(.+)$/.exec(folder);
  return android ? { lead: "In the Files app, under ngfxe:", path: android[1] ?? "" } : { path: folder };
}
