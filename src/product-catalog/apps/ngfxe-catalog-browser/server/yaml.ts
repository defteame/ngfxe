// SPDX-License-Identifier: MPL-2.0
// The catalog's YAML subset (`SCHEMA.md` states it), parsed by a port of `ngfxe-catalog-facts`'s `yaml.rs`. A file the
// library refuses is refused here with the same words; the library's cases (`test/yaml-cases.json`) hold the two
// together.
//
// - block mappings and block sequences only, two spaces per level, a sequence one level below its key;
// - keys are `[a-z][a-z0-9_]*`;
// - scalars are a double-quoted string (escapes `\\` and `\"` only), an integer, `null`, `true` or `false`;
// - an empty sequence is `[]`; no other flow style, and no comment, anchor, tag or tab;
// - one multi-line scalar, for a paragraph: `key: >-`, its lines two spaces deeper than its key, none blank, none
//   indented otherwise and none over `WRAP` columns, read as its lines joined by one space.
//
// A mapping becomes an object in the file's key order (keys are never integers, so the object keeps that order).

import { WRAP } from "../src/model/generated/schema.ts";
import type { Yaml, YamlMap } from "../src/model/wire.ts";

/** A file that is not the catalog's YAML: the reason names the line. */
export class YamlError extends Error {}

interface Line {
  no: number;
  indent: number;
  text: string;
  /** For a `key: >-` line, the paragraph its block reads as (the block's lines are not structure lines). */
  folded: string | null;
}

/** The only block scalar header the subset reads: folded, with strip chomping. */
const FOLDED = ">-";

const KEY = /^[a-z][a-z0-9_]*$/;
const INT = /^-?[0-9]+$/;

/** Splits a mapping line (`key: rest` or `key:`) into its key and the rest (empty when a block follows). */
function splitEntry(text: string): [string, string] | null {
  const colon = text.indexOf(":");
  if (colon < 0) return null;
  const key = text.slice(0, colon);
  const rest = text.slice(colon + 1);
  if (!KEY.test(key) || !(rest === "" || rest.startsWith(" "))) return null;
  return [key, rest.replace(/^ +/, "")];
}

function scalar(text: string, no: number): Yaml {
  switch (text) {
    case "null":
      return null;
    case "true":
      return true;
    case "false":
      return false;
    case "[]":
      return [];
  }
  if (text.startsWith(">") || text.startsWith("|")) {
    throw new YamlError(
      `line ${no}: \`${text}\`: the one block scalar is a paragraph's, \`${FOLDED}\` alone after its key, its lines two spaces deeper`,
    );
  }
  if (text.startsWith('"')) {
    let out = "";
    let i = 1;
    for (;;) {
      if (i >= text.length) throw new YamlError(`line ${no}: a string without its closing quote`);
      const c = text.charAt(i);
      if (c === '"') {
        if (i !== text.length - 1) throw new YamlError(`line ${no}: text after a string's closing quote`);
        return out;
      }
      if (c === "\\") {
        const next = text.charAt(i + 1);
        if (next !== "\\" && next !== '"') {
          throw new YamlError(`line ${no}: escape \`\\${next}\` (only \`\\\\\` and \`\\"\` are written here)`);
        }
        out += next;
        i += 2;
      } else {
        // a run of plain characters at once: the files' strings are long
        let j = i + 1;
        while (j < text.length && text.charCodeAt(j) !== 0x22 && text.charCodeAt(j) !== 0x5c) j++;
        out += text.slice(i, j);
        i = j;
      }
    }
  }
  if (INT.test(text)) {
    const n = Number(text);
    if (!Number.isSafeInteger(n)) throw new YamlError(`line ${no}: integer out of range`);
    return n;
  }
  throw new YamlError(
    `line ${no}: \`${text}\` is not a quoted string, an integer, null, true, false or [] (strings are always double-quoted)`,
  );
}

class Parser {
  private pos = 0;
  private readonly lines: Line[];

  constructor(lines: Line[]) {
    this.lines = lines;
  }

  peek(): Line | undefined {
    return this.lines[this.pos];
  }

  /** Reads the block that starts at the current line, indented by `indent`. */
  private block(indent: number): Yaml {
    const l = this.peek();
    return l !== undefined && isItem(l.text) ? this.seq(indent) : this.map(indent);
  }

  map(indent: number): YamlMap {
    const out: YamlMap = {};
    for (;;) {
      const l = this.peek();
      if (l === undefined || l.indent < indent) break;
      if (l.indent > indent) {
        throw new YamlError(`line ${l.no}: indented by ${l.indent} where ${indent} is expected`);
      }
      if (isItem(l.text)) break;
      const entry = splitEntry(l.text);
      if (entry === null) throw new YamlError(`line ${l.no}: not a \`key: value\` line (keys are [a-z][a-z0-9_]*)`);
      const [key, rest] = entry;
      if (Object.hasOwn(out, key)) throw new YamlError(`line ${l.no}: key \`${key}\` twice`);
      this.pos++;
      if (l.folded !== null) out[key] = l.folded;
      else if (rest === "") {
        const next = this.peek();
        if (next?.indent !== indent + 2) {
          throw new YamlError(`line ${l.no}: \`${key}:\` has no value (a block two spaces deeper, or null, or [])`);
        }
        out[key] = this.block(indent + 2);
      } else {
        out[key] = scalar(rest, l.no);
      }
    }
    return out;
  }

  private seq(indent: number): Yaml[] {
    const out: Yaml[] = [];
    for (;;) {
      const l = this.peek();
      if (l === undefined) break;
      if (l.indent !== indent || !isItem(l.text)) {
        if (l.indent > indent) {
          throw new YamlError(`line ${l.no}: indented by ${l.indent} where ${indent} is expected`);
        }
        break;
      }
      const item = l.text.slice(2);
      if (item === "") throw new YamlError(`line ${l.no}: an empty sequence item`);
      if (splitEntry(item) !== null) {
        // a mapping item: its first entry sits after the dash, the rest two spaces deeper
        l.indent = indent + 2;
        l.text = item;
        out.push(this.map(indent + 2));
      } else {
        this.pos++;
        out.push(scalar(item, l.no));
      }
    }
    return out;
  }
}

function isItem(text: string): boolean {
  return text === "-" || text.startsWith("- ");
}

/** A text's length in characters, a surrogate pair counted as one (as Rust counts `char`s). */
export function chars(s: string): number {
  return s.replace(/[\uD800-\uDBFF][\uDC00-\uDFFF]/g, "_").length;
}

/** The number of spaces a line begins with. */
function leading(line: string): number {
  let n = 0;
  while (n < line.length && line.charCodeAt(n) === 0x20) n++;
  return n;
}

/** The column of a line's key when its value is a folded block (`key: >-` or `- key: >-`), or null. */
function foldedKey(indent: number, body: string): number | null {
  const item = body.startsWith("- ");
  const entry = splitEntry(item ? body.slice(2) : body);
  return entry?.[1] === FOLDED ? indent + (item ? 2 : 0) : null;
}

/** Reads a folded block from raw line `from` (its header is line `after`): every line at `indent`, no blank line
 *  inside, none over {@link WRAP} columns. Returns the paragraph and the number of raw lines taken. */
function readFolded(raw: string[], from: number, after: number, indent: number): [string, number] {
  const words: string[] = [];
  let taken = 0;
  let blank: number | null = null;
  for (let i = from; i < raw.length; i++) {
    const line = raw[i] ?? "";
    const no = after + 1 + (i - from);
    const at = leading(line);
    if (at === line.length) {
      blank ??= no;
      continue;
    }
    if (at < indent) break;
    if (blank !== null) {
      throw new YamlError(`line ${blank}: a blank line inside a paragraph's block (a paragraph is one)`);
    }
    if (at > indent) {
      throw new YamlError(
        `line ${no}: indented by ${at} in a paragraph's block indented by ${indent} (no line is indented more)`,
      );
    }
    if (line.includes("\t")) throw new YamlError(`line ${no}: a tab`);
    if (line.endsWith("\r")) throw new YamlError(`line ${no}: a CR line ending (LF only)`);
    if (line.endsWith(" ")) throw new YamlError(`line ${no}: trailing space`);
    if (chars(line) > WRAP) {
      throw new YamlError(`line ${no}: ${chars(line)} columns: a paragraph's block is wrapped at ${WRAP}`);
    }
    words.push(line.slice(at));
    taken = i - from + 1;
  }
  if (words.length === 0) {
    throw new YamlError(
      `line ${after}: \`${FOLDED}\` with no line after it (a paragraph's lines are two spaces deeper than its key)`,
    );
  }
  return [words.join(" "), taken];
}

/** Reads a document of the subset: a mapping. Throws a {@link YamlError} that names the line. */
export function parseYaml(text: string): YamlMap {
  const lines: Line[] = [];
  const all = text.split("\n");
  let i = 0;
  while (i < all.length) {
    const no = i + 1;
    const raw = all[i] ?? "";
    i++;
    if (raw.includes("\t")) throw new YamlError(`line ${no}: a tab`);
    if (raw.endsWith("\r")) throw new YamlError(`line ${no}: a CR line ending (LF only)`);
    const indent = leading(raw);
    if (indent === raw.length) continue;
    if (raw.charCodeAt(indent) === 0x23) throw new YamlError(`line ${no}: a comment (notes go in \`note:\` fields)`);
    if (raw.endsWith(" ")) throw new YamlError(`line ${no}: trailing space`);
    const body = raw.slice(indent);
    const key = foldedKey(indent, body);
    let folded: string | null = null;
    if (key !== null) {
      const [paragraph, taken] = readFolded(all, i, no, key + 2);
      folded = paragraph;
      i += taken;
    }
    lines.push({ no, indent, text: body, folded });
  }
  const p = new Parser(lines);
  const v = p.map(0);
  const rest = p.peek();
  if (rest !== undefined) throw new YamlError(`line ${rest.no}: unexpected \`${rest.text}\``);
  return v;
}
