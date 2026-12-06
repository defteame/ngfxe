// SPDX-License-Identifier: MPL-2.0
// The check a catalog file is held to: a port of `ngfxe-catalog-facts`'s `check` (`schema.rs`, `schema/holding.rs`), in
// its words, over the schema's tables as the library writes them (`src/model/generated/schema.ts`). The library's
// cases (`test/schema-cases.json`) hold the port to it.

import { type SchemaRow, type SchemaType, isMap } from "../src/model/facts.ts";
import { FACT, MARKUP, NOTABLE_MAX, PARAGRAPH_MAX, TAGS, WORD_MAX } from "../src/model/generated/schema.ts";
import type { Yaml } from "../src/model/wire.ts";
import { chars } from "./yaml.ts";

const tags: readonly string[] = TAGS;
const markup: readonly string[] = MARKUP;

/** Whether `e` is an evidence string: one tag, or several distinct tags separated by one space. */
export function isEvidence(e: string): boolean {
  const list = e.split(" ");
  return list.every((t, i) => tags.includes(t) && !list.slice(0, i).includes(t));
}

/** The findings for a paragraph's text (the library's `paragraph_findings`, in its words). */
function paragraphFindings(text: string, max: number): string[] {
  const out: string[] = [];
  const n = chars(text);
  if (n > max) out.push(`${n} characters: a paragraph here holds at most ${max}`);
  if (/[\n\r\t]/.test(text)) out.push("a line break or a tab: a paragraph is one, its block wraps it");
  if (text.startsWith(" ") || text.endsWith(" ") || text.includes("  ")) out.push("a space at an end, or two together");
  // the first mark in the text, as the library finds it
  const mark = Array.from(text).find((c) => markup.includes(c));
  if (mark !== undefined) out.push(`\`${mark}\`: plain text, no Markdown or markup`);
  if (text.includes("http://") || text.includes("https://") || text.includes("](")) {
    out.push("an address: a paragraph's sources name it (`source`, `sources.web`)");
  }
  const word = text.split(" ").find((w) => chars(w) > WORD_MAX);
  if (word !== undefined) {
    out.push(`a word of ${chars(word)} characters: no line of the block could hold it (at most ${WORD_MAX})`);
  }
  return out;
}

/** A type in the library's words (`describe`). */
function holds(ty: SchemaType): string {
  switch (ty.kind) {
    case "str":
      return "a string";
    case "int":
      return "an integer";
    case "enum":
      return `one of \`${ty.set.join("`, `")}\``;
    case "strs":
      return "a list of strings";
    case "enums":
      return `a list of \`${ty.set.join("`, `")}\``;
    case "facts":
      return "a fact, or a list of facts";
    case "paragraph":
      return "a paragraph, or a list of paragraphs";
    case "notable":
      return "a list of notable facts";
    case "map":
      return "a mapping";
    case "maps":
      return "a list of mappings";
  }
}

/** A finding of the check: the key's path and what is wrong with it. */
export interface Finding {
  at: string;
  message: string;
}

class Checker {
  readonly findings: Finding[] = [];

  private say(at: string, message: string): void {
    this.findings.push({ at, message });
  }

  private fact(v: Yaml, at: string): void {
    this.map(v, FACT, at);
    if (!isMap(v)) return;
    const evidence = typeof v.evidence === "string" ? v.evidence : "";
    if (evidence !== "" && !isEvidence(evidence)) {
      this.say(
        `${at}.evidence`,
        `\`${evidence}\` is not an evidence tag or a list of distinct tags (${TAGS.join(", ")})`,
      );
    }
    const unknown = evidence === "[U]";
    const value = v.value;
    if (value === null && Object.hasOwn(v, "value") && !unknown)
      this.say(at, "a null value is an unknown: evidence `[U]`");
    else if (typeof value === "string" && unknown) {
      this.say(at, `an unknown (\`[U]\`) has a null value; what is unknown goes in \`note\` (found \`${value}\`)`);
    } else if (typeof value === "string" && value.trim() === "") this.say(`${at}.value`, "empty");
  }

  private paragraph(v: Yaml, at: string, max: number): void {
    this.fact(v, at);
    if (!isMap(v) || typeof v.value !== "string") return;
    for (const f of paragraphFindings(v.value, max)) this.say(`${at}.value`, f);
  }

  private value(v: Yaml, ty: SchemaType, at: string): void {
    let ok = false;
    switch (ty.kind) {
      case "str":
        ok = typeof v === "string";
        if (typeof v === "string" && (v.trim() === "" || v.trim() !== v)) this.say(at, "empty, or with outer spaces");
        break;
      case "int":
        ok = typeof v === "number";
        break;
      case "enum":
        ok = typeof v === "string";
        if (typeof v === "string" && !ty.set.includes(v)) this.say(at, `\`${v}\` is not one of ${ty.set.join(", ")}`);
        break;
      case "strs":
        ok = Array.isArray(v);
        if (Array.isArray(v)) {
          v.forEach((it, i) => {
            if (typeof it !== "string" || it.trim() === "") this.say(`${at}[${i}]`, "not a string");
          });
        }
        break;
      case "enums":
        ok = Array.isArray(v);
        if (Array.isArray(v)) {
          v.forEach((it, i) => {
            if (typeof it !== "string" || !ty.set.includes(it))
              this.say(`${at}[${i}]`, `not one of ${ty.set.join(", ")}`);
          });
        }
        break;
      case "facts":
        ok = isMap(v) || Array.isArray(v);
        if (isMap(v)) this.fact(v, at);
        else if (Array.isArray(v)) {
          if (v.length < 2) this.say(at, "a list of facts has two or more (one fact is a mapping)");
          v.forEach((it, i) => this.fact(it, `${at}[${i}]`));
        }
        break;
      case "paragraph":
        ok = isMap(v) || Array.isArray(v);
        if (isMap(v)) this.paragraph(v, at, PARAGRAPH_MAX);
        else if (Array.isArray(v)) {
          if (v.length < 2) this.say(at, "a list of facts has two or more (one fact is a mapping)");
          v.forEach((it, i) => this.paragraph(it, `${at}[${i}]`, PARAGRAPH_MAX));
        }
        break;
      case "notable":
        ok = Array.isArray(v);
        if (Array.isArray(v)) {
          v.forEach((it, i) => {
            this.paragraph(it, `${at}[${i}]`, NOTABLE_MAX);
            if (!isMap(it) || typeof it.value !== "string") {
              this.say(`${at}[${i}]`, "a notable fact is known (no `[U]`: a list with none is empty)");
            }
          });
        }
        break;
      case "map":
        ok = isMap(v);
        if (ok) this.map(v, ty.fields, at);
        break;
      case "maps":
        ok = Array.isArray(v);
        if (Array.isArray(v)) v.forEach((it, i) => this.map(it, ty.fields, `${at}[${i}]`));
        break;
    }
    if (!ok) this.say(at, `not ${holds(ty)}`);
  }

  map(v: Yaml, rows: readonly SchemaRow[], at: string): void {
    if (!isMap(v)) {
      this.say(at, "not a mapping");
      return;
    }
    for (const k of Object.keys(v)) {
      if (!rows.some((f) => f.key === k)) {
        this.say(at, `unknown key \`${k}\` (its keys: ${rows.map((f) => f.key).join(", ")})`);
      }
    }
    const inherits = Object.hasOwn(v, "same_as");
    for (const row of rows) {
      const here = at === "" ? row.key : `${at}.${row.key}`;
      const x = v[row.key];
      if (!Object.hasOwn(v, row.key) || x === undefined) {
        if (row.req === "own" && !inherits) this.say(here, "missing (or the section names a `same_as`)");
        else if (row.req !== "may" && row.req !== "own") this.say(here, "missing");
      } else if (x === null) {
        if (row.req === "must" || row.req === "own") this.say(here, "null (the key is required)");
      } else this.value(x, row.ty, here);
    }
  }
}

/** Every finding of a document held to a table of the schema (`TABLES["facts.yaml"]`, …), each with its key's
 *  path. */
export function check(doc: Yaml, table: readonly SchemaRow[]): Finding[] {
  const c = new Checker();
  c.map(doc, table, "");
  return c.findings;
}
