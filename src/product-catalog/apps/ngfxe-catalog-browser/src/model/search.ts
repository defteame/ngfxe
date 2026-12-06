// SPDX-License-Identifier: MPL-2.0
// Sentence search over the statements: each hit names its cell and shows the sentence that holds the words, marked.
//
// **Matching**: a query is split into words (letters and digits), ignoring case. A sentence matches where its words
// begin with the query's, in order, with at most three other words between two of them: `FM radio` finds "an FM
// stereo radio" and "the FM radio with RDS"; `118.4` finds "118.4 kbit/s".
// **What is searched**: each product type's own statements, not what it shows of its model through `same_as`, so a
// variant's inherited text is found once, under the type that holds it.
//
// Pure functions over the catalog's YAML; the server runs them for `GET /api/search`.

import { cellsOf } from "./facts.ts";
import type { YamlMap } from "./wire.ts";

/** A part a search reads: the account's paragraphs, its notable facts, the specification, or the engineering cells
 *  (every other section of `facts.yaml`). */
export type SearchPart = "account" | "notable" | "spec" | "facts";

export const SEARCH_PARTS: readonly SearchPart[] = ["account", "notable", "spec", "facts"];

/** The parts searched by default: the prose and the specification. */
export const DEFAULT_PARTS: readonly SearchPart[] = ["account", "notable", "spec"];

export const PART_TITLES: Readonly<Record<SearchPart, string>> = {
  account: "the account",
  notable: "the notable facts",
  spec: "the specification",
  facts: "the engineering cells",
};

/** Words to find: anywhere in the parts searched (`within` null), or only in one section (`about`) or one cell
 *  (`spec.media`), as in `about~music`. */
export interface Needle {
  text: string;
  within: string | null;
}

/** A sentence that holds the words. */
export interface Hit {
  /** The product type that holds the statement. */
  id: string;
  /** The cell (`about.overview`, `spec.media`, `parts.fm`) and the statement's index in it. */
  cell: string;
  index: number;
  evidence: string;
  /** The sentence, cut around the words when long (`…` marks a cut), and the words' offsets in it. */
  text: string;
  marks: [from: number, to: number][];
}

export interface SearchResult {
  /** The hits in the catalog's order (product type, then cell), at most [[HIT_LIMIT]]. */
  hits: Hit[];
  /** The number of hits in all, and of product types with a hit. */
  total: number;
  types: number;
}

/** The most hits one result returns. */
export const HIT_LIMIT = 1500;
/** The most other words allowed between two words of a query. */
const GAP = 3;
/** The longest sentence shown whole; a longer one is cut around the words. */
const LONGEST = 220;

const WORD = /[\p{L}\p{N}]+/gu;

function words(text: string): { word: string; from: number; to: number }[] {
  return [...text.matchAll(WORD)].map((m) => ({ word: m[0].toLowerCase(), from: m.index, to: m.index + m[0].length }));
}

/** The runs of a text that match a query's words, as offsets; runs never overlap. */
export function findWords(text: string, needle: string): [number, number][] {
  const want = words(needle).map((w) => w.word);
  if (want.length === 0) return [];
  const have = words(text);
  const out: [number, number][] = [];
  let i = 0;
  while (i < have.length) {
    const first = have[i];
    if (first?.word.startsWith(want[0] ?? "") !== true) {
      i++;
      continue;
    }
    let at = i;
    let ok = true;
    for (const w of want.slice(1)) {
      let found = -1;
      for (let t = at + 1; t <= Math.min(have.length - 1, at + 1 + GAP); t++) {
        if (have[t]?.word.startsWith(w) === true) {
          found = t;
          break;
        }
      }
      if (found < 0) {
        ok = false;
        break;
      }
      at = found;
    }
    if (ok) {
      out.push([first.from, have[at]?.to ?? first.to]);
      i = at + 1;
    } else i++;
  }
  return out;
}

/** A paragraph's sentences with their start offsets. A sentence ends at `.`, `!` or `?` before a space and a capital,
 *  a digit, a quotation mark or a bracket, the same rule as `firstSentence`. */
export function sentences(text: string): { text: string; from: number }[] {
  const out: { text: string; from: number }[] = [];
  let at = 0;
  for (const m of text.matchAll(/(?<=[.!?])\s+(?=[A-Z0-9"'(‘“])/g)) {
    out.push({ text: text.slice(at, m.index), from: at });
    at = m.index + m[0].length;
  }
  out.push({ text: text.slice(at), from: at });
  return out.filter((s) => s.text.trim() !== "");
}

/** The marks sorted, with overlapping or touching marks merged. */
function merge(marks: [number, number][]): [number, number][] {
  const sorted = [...marks].sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const out: [number, number][] = [];
  for (const m of sorted) {
    const last = out.at(-1);
    if (last !== undefined && m[0] <= last[1]) last[1] = Math.max(last[1], m[1]);
    else out.push([m[0], m[1]]);
  }
  return out;
}

/** A sentence as a hit shows it: whole, or cut around its first mark when long. `…` marks text left out, including
 *  the statement's sentences before or after this one. */
export function snippet(
  sentence: string,
  marks: [number, number][],
  first: boolean,
  last: boolean,
): { text: string; marks: [number, number][] } {
  let from = 0;
  let to = sentence.length;
  const lead = marks[0];
  if (sentence.length > LONGEST && lead !== undefined) {
    from = Math.max(0, lead[0] - 80);
    // start at a word
    if (from > 0) {
      const space = sentence.lastIndexOf(" ", from);
      from = space < 0 ? 0 : space + 1;
    }
    to = Math.min(sentence.length, Math.max(from + LONGEST, lead[1] + 20));
    if (to < sentence.length) {
      const space = sentence.indexOf(" ", to);
      to = space < 0 ? sentence.length : space;
    }
  }
  const before = from > 0 || !first ? "… " : "";
  const after = to < sentence.length || !last ? " …" : "";
  const text = `${before}${sentence.slice(from, to).trim()}${after}`;
  const shift = before.length - from - (sentence.slice(from, to).length - sentence.slice(from, to).trimStart().length);
  const kept = marks.filter(([a, b]) => a >= from && b <= to).map(([a, b]): [number, number] => [a + shift, b + shift]);
  return { text, marks: kept };
}

export function partOf(cell: string): SearchPart {
  if (cell === "about.notable") return "notable";
  if (cell.startsWith("about.")) return "account";
  if (cell.startsWith("spec.")) return "spec";
  return "facts";
}

/** Whether a needle searches a cell: only its section or cell when it has `within`, else the parts asked. */
function reads(needle: Needle, cell: string, parts: readonly SearchPart[]): boolean {
  if (needle.within === null) return parts.includes(partOf(cell));
  return needle.within.includes(".") ? cell === needle.within : cell.startsWith(`${needle.within}.`);
}

/** The needles' hits in the product types' own statements, in the parts asked. */
export function searchStatements(
  products: readonly { id: string; facts: YamlMap | null }[],
  needles: readonly Needle[],
  parts: readonly SearchPart[],
): SearchResult {
  const hits: Hit[] = [];
  let total = 0;
  const types = new Set<string>();
  const live = needles.filter((n) => words(n.text).length > 0);
  if (live.length === 0) return { hits, total, types: 0 };
  for (const p of products) {
    if (p.facts === null) continue;
    for (const [cell, statements] of cellsOf(p.facts)) {
      const asked = live.filter((n) => reads(n, cell, parts));
      if (asked.length === 0) continue;
      statements.forEach((s, index) => {
        if (s.value === null) return;
        const all = sentences(s.value);
        all.forEach((sentence, k) => {
          const marks = merge(asked.flatMap((n) => findWords(sentence.text, n.text)));
          if (marks.length === 0) return;
          total++;
          types.add(p.id);
          if (hits.length >= HIT_LIMIT) return;
          const cut = snippet(sentence.text, marks, k === 0, k === all.length - 1);
          hits.push({ id: p.id, cell, index, evidence: s.evidence, text: cut.text, marks: cut.marks });
        });
      });
    }
  }
  return { hits, total, types: types.size };
}

/** A needle in URL form: `~words` anywhere, `about~words` in a section, `spec.media~words` in a cell. */
export function needleParam(n: Needle): string {
  return `${n.within ?? ""}~${n.text}`;
}

/** The needle a URL parameter writes, or null if it is not one. */
export function readNeedle(param: string): Needle | null {
  const cut = param.indexOf("~");
  if (cut < 0) return null;
  const within = param.slice(0, cut);
  const text = param.slice(cut + 1);
  if (within !== "" && !/^[a-z_]+(?:\.[a-z_]+)?$/.test(within)) return null;
  return { text, within: within === "" ? null : within };
}
