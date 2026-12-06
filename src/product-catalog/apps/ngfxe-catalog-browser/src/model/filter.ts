// SPDX-License-Identifier: MPL-2.0
// The query box's filter language: free text and field terms.
//
//     family:upp soc:"UPP8M v3*" has:camera -category:terminal year>=2003
//
// - **A word** (`6610`, `"lcd color"`) matches the row's names: designators, models, aliases, chips, part names and
//   numbers; with the deep search on, also any statement or note. `text:word` always searches statements and notes.
// - **`field:value`** (or `=`; `!=` negates) matches the whole value, ignoring case; `*` matches any run of characters
//   (`soc:"UPP8M v3*"`); comma-separated values are alternatives (`family:upp,wd2`); quote a value with a space, a
//   comma or a bracket. A list field matches when one entry does; an inventory item matches by id or name.
// - **`field~text`**: the value contains the text.
// - **`field<n`, `<=`, `>`, `>=`**, and **`field:a..b`** (either end optional), for numbers and dates. A date is as
//   precise as written (`2003`, `2003-Q2`, `2003-06`, `2003-06-17`) and compares as that span (`model/dates.ts`):
//   `released:2003` is "inside 2003", `released<=2004-Q2` "starts before July 2004".
// - **`has:name`**: the field `name` is not empty, `false` or zero, or the row carries hardware of the kind `name`
//   (`has:camera`), or a special name holds (`has:photo`, `has:firmware`, …). **`no:name`** is its opposite.
// - **`-term`**, `!term` or `NOT term` negates; terms side by side are all required (`AND` is optional); **`OR`** (or
//   `|`) gives alternatives, binding looser than AND; brackets group.
//
// Parsing never fails: an unreadable part is reported with its place in the text ([[Issue]]) and the rest applies, so
// a half-typed query still filters.

import { type DateOp, dateHolds, dateWithin, parsePartialDate } from "./dates.ts";
import { type Catalogue, type FieldDef, present } from "./fields.ts";
import { type CellColumn, type DeepText, type FieldValue, type Row, cellOf } from "./wire.ts";

export type Op = ":" | "~" | "<" | "<=" | ">" | ">=";

export type Node =
  | { t: "and" | "or"; kids: Node[] }
  | { t: "not"; kid: Node }
  | { t: "text"; text: string; deep: boolean; from: number; to: number }
  | { t: "field"; field: string; op: Op; values: string[]; from: number; to: number }
  | { t: "has"; name: string; from: number; to: number };

/** A part of the query that could not be read or applied, and why. */
export interface Issue {
  from: number;
  to: number;
  message: string;
}

export interface Parsed {
  node: Node | null;
  issues: Issue[];
}

interface Token {
  kind: "(" | ")" | "or" | "and" | "not" | "term";
  from: number;
  to: number;
  text: string;
}

/** Splits the text into brackets, `AND`/`OR`/`NOT` and terms; a quoted run inside a term keeps its spaces. */
function tokens(src: string): Token[] {
  const out: Token[] = [];
  let i = 0;
  while (i < src.length) {
    const c = src.charAt(i);
    if (c === " " || c === "\t" || c === "\n") {
      i++;
      continue;
    }
    if (c === "(" || c === ")") {
      out.push({ kind: c, from: i, to: i + 1, text: c });
      i++;
      continue;
    }
    if (c === "|") {
      out.push({ kind: "or", from: i, to: i + 1, text: c });
      i++;
      continue;
    }
    // a bracket negated: `-(a OR b)`
    if ((c === "-" || c === "!") && src.charAt(i + 1) === "(") {
      out.push({ kind: "not", from: i, to: i + 1, text: c });
      i++;
      continue;
    }
    const from = i;
    let quoted = false;
    while (i < src.length) {
      const d = src.charAt(i);
      if (quoted) {
        if (d === "\\" && i + 1 < src.length) i++;
        else if (d === '"') quoted = false;
      } else if (d === '"') quoted = true;
      else if (d === " " || d === "\t" || d === "\n" || d === ")" || d === "|") break;
      else if (d === "(" && i > from) break;
      i++;
    }
    const text = src.slice(from, i);
    const kind = text === "OR" ? "or" : text === "AND" ? "and" : text === "NOT" ? "not" : "term";
    out.push({ kind, from, to: i, text });
  }
  return out;
}

/** A written value with its quotes removed and its escapes resolved. */
export function unquote(text: string): string {
  if (!text.startsWith('"')) return text;
  let out = "";
  for (let i = 1; i < text.length; i++) {
    const c = text.charAt(i);
    if (c === "\\" && i + 1 < text.length) out += text.charAt(++i);
    else if (c === '"') break;
    else out += c;
  }
  return out;
}

/** A value as the language writes it, quoted where it would otherwise end, split or read as an operator. */
export function quote(value: string): string {
  return value === "" || /[\s,()"|]|^[-!]|\.\./.test(value) ? `"${value.replace(/[\\"]/g, "\\$&")}"` : value;
}

/** Splits at the commas outside quotes. */
function splitValues(text: string): string[] {
  const out: string[] = [];
  let from = 0;
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text.charAt(i);
    if (quoted) {
      if (c === "\\") i++;
      else if (c === '"') quoted = false;
    } else if (c === '"') quoted = true;
    else if (c === ",") {
      out.push(text.slice(from, i));
      from = i + 1;
    }
  }
  out.push(text.slice(from));
  return out;
}

const FIELD = /^([A-Za-z][A-Za-z0-9_.-]*?)(<=|>=|!=|:|=|~|<|>)/;

/** Parses one term: any `-` or `!`, then `field op values`, `has:name` or free text. */
function term(tok: Token, issues: Issue[]): Node | null {
  let text = tok.text;
  let negate = false;
  while (text.length > 1 && (text.startsWith("-") || text.startsWith("!"))) {
    negate = !negate;
    text = text.slice(1);
  }
  const wrap = (n: Node): Node => (negate ? { t: "not", kid: n } : n);
  const at = { from: tok.from, to: tok.to };
  const m = FIELD.exec(text);
  if (m === null) {
    const word = unquote(text);
    if (word === "") return null;
    return wrap({ t: "text", text: word, deep: false, ...at });
  }
  const field = (m[1] ?? "").toLowerCase();
  const rawOp = m[2] ?? ":";
  const rest = text.slice(m[0].length);
  if (rest === "") {
    issues.push({ ...at, message: `\`${m[0]}\` has no value yet` });
    return null;
  }
  const values = splitValues(rest).map(unquote);
  if (field === "has" || field === "no") {
    if (rawOp !== ":" && rawOp !== "=")
      issues.push({ ...at, message: `\`${field}\` takes a name after a colon: \`${field}:photo\`` });
    const kids = values.filter((v) => v !== "").map((name): Node => ({ t: "has", name: name.toLowerCase(), ...at }));
    if (kids.length === 0) return null;
    const any: Node = kids.length === 1 && kids[0] !== undefined ? kids[0] : { t: "or", kids };
    return field === "no" ? (negate ? any : { t: "not", kid: any }) : wrap(any);
  }
  if (field === "text" || field === "any") {
    const kids = values.filter((v) => v !== "").map((v): Node => ({ t: "text", text: v, deep: true, ...at }));
    if (kids.length === 0) return null;
    return wrap(kids.length === 1 && kids[0] !== undefined ? kids[0] : { t: "or", kids });
  }
  if (rawOp === "!=") return wrap({ t: "not", kid: { t: "field", field, op: ":", values, ...at } });
  const op: Op = rawOp === "=" ? ":" : (rawOp as Op);
  return wrap({ t: "field", field, op, values, ...at });
}

/** Parses a query. Never throws: what it cannot read goes to `issues`, and the rest is the node. */
export function parseQuery(src: string): Parsed {
  const toks = tokens(src);
  const issues: Issue[] = [];
  let pos = 0;

  const all = (kids: Node[], t: "and" | "or"): Node | null =>
    kids.length === 0 ? null : kids.length === 1 && kids[0] !== undefined ? kids[0] : { t, kids };

  function unary(): Node | null {
    const tok = toks[pos];
    if (tok === undefined) return null;
    if (tok.kind === "not") {
      pos++;
      const kid = unary();
      if (kid === null) {
        issues.push({ from: tok.from, to: tok.to, message: "`NOT` with nothing after it" });
        return null;
      }
      return { t: "not", kid };
    }
    if (tok.kind === "(") {
      pos++;
      const inner = or();
      const close = toks[pos];
      if (close?.kind === ")") pos++;
      else issues.push({ from: tok.from, to: tok.to, message: "a bracket that is not closed" });
      return inner;
    }
    if (tok.kind === "term") {
      pos++;
      return term(tok, issues);
    }
    return null;
  }

  function and(): Node | null {
    const kids: Node[] = [];
    for (;;) {
      const tok = toks[pos];
      if (tok === undefined || tok.kind === ")" || tok.kind === "or") break;
      if (tok.kind === "and") {
        pos++;
        continue;
      }
      const before = pos;
      const kid = unary();
      if (kid !== null) kids.push(kid);
      if (pos === before) pos++;
    }
    return all(kids, "and");
  }

  function or(): Node | null {
    const kids: Node[] = [];
    for (;;) {
      const kid = and();
      if (kid !== null) kids.push(kid);
      const tok = toks[pos];
      if (tok?.kind !== "or") break;
      pos++;
      if (toks[pos] === undefined) issues.push({ from: tok.from, to: tok.to, message: "`OR` with nothing after it" });
    }
    return all(kids, "or");
  }

  const kids: Node[] = [];
  while (pos < toks.length) {
    const kid = or();
    if (kid !== null) kids.push(kid);
    const tok = toks[pos];
    if (tok?.kind === ")") {
      issues.push({ from: tok.from, to: tok.to, message: "a closing bracket with none open" });
      pos++;
    }
  }
  return { node: all(kids, "and"), issues };
}

/** A term the query requires, with its place in the text. */
export interface QueryTerm {
  from: number;
  to: number;
  text: string;
  node: Node;
}

/** The terms a query requires, one chip each among the active filters. A term is a word, a `field:value` or a
 *  bracket, with any `-`, `!` or `NOT`. A query with an `OR` outside brackets is one term (`a b OR c` is
 *  `(a b) OR c`). An `AND` is not a term, nor is what parses to nothing (a half-typed `family:`, a lone `NOT`). */
export function queryTerms(src: string): QueryTerm[] {
  const toks = tokens(src);
  let depth = 0;
  let alternatives = false;
  for (const t of toks) {
    if (t.kind === "(") depth++;
    else if (t.kind === ")") depth = Math.max(0, depth - 1);
    else if (t.kind === "or" && depth === 0) alternatives = true;
  }
  const spans: { from: number; to: number }[] = [];
  const first = toks[0];
  const last = toks.at(-1);
  if (alternatives) {
    if (first !== undefined && last !== undefined) spans.push({ from: first.from, to: last.to });
  } else {
    let i = 0;
    while (i < toks.length) {
      const start = toks[i];
      if (start === undefined) break;
      if (start.kind === "and" || start.kind === ")") {
        i++;
        continue;
      }
      const at = i;
      while (toks[i]?.kind === "not") i++;
      if (toks[i]?.kind === "(") {
        let d = 0;
        do {
          const k = toks[i]?.kind;
          if (k === "(") d++;
          else if (k === ")") d--;
          i++;
        } while (i < toks.length && d > 0);
      } else if (toks[i]?.kind === "term") i++;
      const end = toks[Math.max(at, i - 1)];
      spans.push({ from: start.from, to: end?.to ?? start.to });
      if (i === at) i++;
    }
  }
  return spans.flatMap(({ from, to }) => {
    const text = src.slice(from, to);
    const { node } = parseQuery(text);
    return node === null ? [] : [{ from, to, text, node }];
  });
}

/** The query without one of its terms (`queryTerms`) and the `AND` before it (after it, for the first term); the rest
 *  stays as written, joined by one space. */
export function withoutTerm(src: string, term: { from: number; to: number }): string {
  let { from, to } = term;
  const before = /(^|\s)AND\s+$/.exec(src.slice(0, from));
  if (before !== null) from = before.index + (before[1] ?? "").length;
  else if (src.slice(0, from).trim() === "") {
    const after = /^\s+AND(?=\s|$)/.exec(src.slice(to));
    if (after !== null) to += after[0].length;
  }
  const left = src.slice(0, from).trimEnd();
  const right = src.slice(to).trimStart();
  return left === "" ? right : right === "" ? left : `${left} ${right}`;
}

/** What a query is applied with. */
export interface FilterContext {
  catalogue: Catalogue;
  /** The fact cells' columns fetched so far, by `section.key`. */
  cells?: ReadonlyMap<string, CellColumn>;
  /** Every statement and note, when fetched. */
  deep?: DeepText | null;
  /** Free text also searches the statements and notes. */
  deepByDefault?: boolean;
  /** Free text filters nothing: the Sentences view finds the rows (`model/search.ts`). */
  textAside?: boolean;
}

/** A query's node without its free text (words and `text:` terms). */
export function withoutText(node: Node | null): Node | null {
  if (node === null) return null;
  switch (node.t) {
    case "text":
      return null;
    case "and":
    case "or": {
      const kids = node.kids.map(withoutText).filter((k): k is Node => k !== null);
      return kids.length === 0 ? null : kids.length === 1 ? (kids[0] ?? null) : { t: node.t, kids };
    }
    case "not": {
      const kid = withoutText(node.kid);
      return kid === null ? null : { t: "not", kid };
    }
    default:
      return node;
  }
}

/** The words the Sentences view looks for, each once: free text and `text:` terms not negated (searched in every part
 *  it reads), and `cell~words` terms on a cell or section (searched there only). */
export function needlesOf(node: Node | null, catalogue: Catalogue): { text: string; within: string | null }[] {
  const out: { text: string; within: string | null }[] = [];
  const add = (text: string, within: string | null) => {
    if (text.trim() !== "" && !out.some((n) => n.text === text && n.within === within)) out.push({ text, within });
  };
  const walk = (n: Node | null) => {
    if (n === null) return;
    if (n.t === "and" || n.t === "or") n.kids.forEach(walk);
    else if (n.t === "text") add(n.text, null);
    else if (n.t === "field" && n.op === "~") {
      const def = catalogue.get(n.field);
      if (def?.lazy === true) for (const v of n.values) add(v, def.id);
    }
    // a negated term looks for an absence: no hits to show
  };
  walk(node);
  return out;
}

export interface Compiled {
  test: (row: Row) => boolean;
  issues: Issue[];
  /** The cell columns the query names that the context does not hold yet. */
  wantCells: string[];
  /** The query searches statements and notes the context does not hold yet. */
  wantDeep: boolean;
}

type Test = (row: Row) => boolean;

/** A test of a string against a written value: the whole string, ignoring case, `*` matching any run. */
export function matcher(pattern: string): (s: string) => boolean {
  const p = pattern.toLowerCase();
  if (!p.includes("*")) return (s) => s.toLowerCase() === p;
  const re = new RegExp(
    `^${p
      .split("*")
      .map((x) => x.replace(/[.+?^${}()|[\]\\]/g, "\\$&"))
      .join(".*")}$`,
    "s",
  );
  return (s) => re.test(s.toLowerCase());
}

/** The strings a field's value is matched as. */
function strings(v: FieldValue | undefined, def: FieldDef): string[] {
  if (v === null || v === undefined) return [];
  if (Array.isArray(v)) return v;
  if (typeof v === "boolean") return [v ? "yes" : "no"];
  if (typeof v === "number") return [String(v)];
  return def.type === "date" || v !== "" ? [v] : [];
}

const YES = new Set(["yes", "true", "1", "y"]);
const NO = new Set(["no", "false", "0", "n"]);

function numberTest(def: FieldDef, op: Op, value: string, issue: (m: string) => void): Test {
  const get = (row: Row): number | null => {
    const v = cellOf(row, def.id);
    return typeof v === "number" ? v : null;
  };
  if (op === ":" && value.includes("..")) {
    const [a = "", b = ""] = value.split("..");
    const lo = a === "" ? null : Number(a);
    const hi = b === "" ? null : Number(b);
    if ((lo !== null && Number.isNaN(lo)) || (hi !== null && Number.isNaN(hi))) {
      issue(`\`${value}\` is not a range of numbers (\`2003..2005\`)`);
      return () => false;
    }
    return (row) => {
      const n = get(row);
      return n !== null && (lo === null || n >= lo) && (hi === null || n <= hi);
    };
  }
  const bound = Number(value);
  if (value.trim() === "" || Number.isNaN(bound)) {
    issue(`\`${value}\` is not a number`);
    return () => false;
  }
  return (row) => {
    const n = get(row);
    if (n === null) return false;
    switch (op) {
      case "<":
        return n < bound;
      case "<=":
        return n <= bound;
      case ">":
        return n > bound;
      case ">=":
        return n >= bound;
      default:
        return n === bound;
    }
  };
}

function dateTest(def: FieldDef, op: Op, value: string, issue: (m: string) => void): Test {
  const get = (row: Row) => {
    const v = cellOf(row, def.id);
    return typeof v === "string" ? parsePartialDate(v) : null;
  };
  const bad = (text: string) => issue(`\`${text}\` is not a date (\`2003\`, \`2003-Q2\`, \`2003-06\`, \`2003-06-17\`)`);
  if (op === ":" && value.includes("..")) {
    const [a = "", b = ""] = value.split("..");
    const from = a === "" ? null : parsePartialDate(a);
    const to = b === "" ? null : parsePartialDate(b);
    if ((a !== "" && from === null) || (b !== "" && to === null)) {
      bad(value);
      return () => false;
    }
    return (row) => {
      const d = get(row);
      return d !== null && dateWithin(d, from, to);
    };
  }
  const bound = parsePartialDate(value);
  if (bound === null) {
    bad(value);
    return () => false;
  }
  const dop: DateOp = op === ":" || op === "~" ? "=" : op;
  return (row) => {
    const d = get(row);
    return d !== null && dateHolds(d, dop, bound);
  };
}

function fieldTest(
  def: FieldDef,
  op: Op,
  value: string,
  ctx: FilterContext,
  want: Set<string>,
  issue: (m: string) => void,
): Test {
  if (def.lazy === true) {
    const column = ctx.cells?.get(def.id);
    if (column === undefined) {
      want.add(def.id);
      return () => false;
    }
    if (op !== ":" && op !== "~") {
      issue(`\`${def.id}\` is text: \`${def.id}~word\` or \`${def.id}:"whole statement"\``);
      return () => false;
    }
    const needle = value.toLowerCase();
    const whole = matcher(value);
    return (row) =>
      (column[row.id] ?? []).some((fact) =>
        op === "~"
          ? (fact.value ?? "").toLowerCase().includes(needle) || (fact.note ?? "").toLowerCase().includes(needle)
          : whole(fact.value ?? ""),
      );
  }
  if (def.type === "number" && (op !== "~" || !Number.isNaN(Number(value)))) return numberTest(def, op, value, issue);
  if (def.type === "date") return dateTest(def, op, value, issue);
  if (op !== ":" && op !== "~") {
    issue(`\`${def.id}\` is not a number or a date: \`${def.id}:value\` or \`${def.id}~text\``);
    return () => false;
  }
  if (def.type === "bool") {
    const v = value.toLowerCase();
    if (!YES.has(v) && !NO.has(v)) {
      issue(`\`${def.id}\` is yes or no`);
      return () => false;
    }
    const wanted = YES.has(v);
    return (row) => cellOf(row, def.id) === wanted;
  }
  const labels = def.labels;
  if (op === "~") {
    const needle = value.toLowerCase();
    return (row) =>
      strings(cellOf(row, def.id), def).some(
        (s) => s.toLowerCase().includes(needle) || (labels?.[s] ?? "").toLowerCase().includes(needle),
      );
  }
  if (value === "") return (row) => !present(cellOf(row, def.id));
  const whole = matcher(value);
  return (row) =>
    strings(cellOf(row, def.id), def).some((s) => whole(s) || (labels?.[s] !== undefined && whole(labels[s])));
}

/** Compiles a parsed query into a row test. */
export function compileQuery(parsed: Parsed, ctx: FilterContext): Compiled {
  const issues = [...parsed.issues];
  const want = new Set<string>();
  let wantDeep = false;
  const { catalogue } = ctx;

  function build(n: Node): Test {
    switch (n.t) {
      case "and": {
        const kids = n.kids.map(build);
        return (row) => kids.every((k) => k(row));
      }
      case "or": {
        const kids = n.kids.map(build);
        return (row) => kids.some((k) => k(row));
      }
      case "not": {
        const kid = build(n.kid);
        return (row) => !kid(row);
      }
      case "text": {
        const needle = n.text.toLowerCase();
        const deep = n.deep || ctx.deepByDefault === true;
        const names: Test = (row) => catalogue.text(row).includes(needle);
        if (!deep) return names;
        const all = ctx.deep;
        if (all === undefined || all === null) {
          wantDeep = true;
          return n.deep ? () => false : names;
        }
        return (row) => names(row) || (all[row.id] ?? "").includes(needle);
      }
      case "has": {
        const special = catalogue.has.get(n.name);
        if (special !== undefined) return special.test;
        const def = catalogue.get(n.name);
        if (def === undefined) {
          issues.push({
            from: n.from,
            to: n.to,
            message: `\`has:${n.name}\`: no field or kind of hardware is called \`${n.name}\``,
          });
          return () => false;
        }
        if (def.lazy === true) {
          const column = ctx.cells?.get(def.id);
          if (column === undefined) {
            want.add(def.id);
            return () => false;
          }
          return (row) => (column[row.id] ?? []).some((fact) => fact.value !== null);
        }
        return (row) => present(cellOf(row, def.id));
      }
      case "field": {
        const def = catalogue.get(n.field);
        if (def === undefined) {
          issues.push({
            from: n.from,
            to: n.to,
            message: `no field is called \`${n.field}\`; to search for the text itself, quote it`,
          });
          // the words still filter, as free text
          const needle = n.values.join(",").toLowerCase();
          return (row) => catalogue.text(row).includes(needle);
        }
        const issue = (message: string) => issues.push({ from: n.from, to: n.to, message });
        const kids = n.values.map((v) => fieldTest(def, n.op, v, ctx, want, issue));
        return kids.length === 1 && kids[0] !== undefined ? kids[0] : (row) => kids.some((k) => k(row));
      }
    }
  }

  const node = ctx.textAside === true ? withoutText(parsed.node) : parsed.node;
  const test = node === null ? () => true : build(node);
  return { test, issues, wantCells: [...want], wantDeep };
}

/** One completion the query box offers. */
export interface Suggestion {
  /** What is shown. */
  label: string;
  /** What replaces the text from `from` to `to`. */
  insert: string;
  /** Text beside it: a field's title, a value's count. */
  detail: string;
}

export interface Completion {
  from: number;
  to: number;
  options: Suggestion[];
}

/** The values a field holds over the rows with their counts, commonest first. */
export function fieldValues(def: FieldDef, rows: readonly Row[]): { value: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const row of rows) for (const s of strings(cellOf(row, def.id), def)) counts.set(s, (counts.get(s) ?? 0) + 1);
  return [...counts]
    .map(([value, count]) => ({ value, count }))
    .sort((a, b) => b.count - a.count || (a.value < b.value ? -1 : 1));
}

/** The query without the term at the cursor, to count that term's completions over the rows the rest lets through;
 *  unchanged when the cursor is in no term. */
export function withoutTermAt(src: string, cursor: number): string {
  const tok = tokens(src.slice(0, cursor)).at(-1);
  if (tok?.kind !== "term" || tok.to !== cursor) return src;
  // the term may run on past the cursor
  const whole = tokens(src).find((t) => t.from === tok.from);
  return (src.slice(0, tok.from) + src.slice(whole?.to ?? tok.to)).trim();
}

/** The completions at the cursor: field names while a name is typed, or after a colon the field's values in `rows`
 *  with their counts. */
export function completeQuery(
  src: string,
  cursor: number,
  catalogue: Catalogue,
  rows: readonly Row[],
  limit = 12,
): Completion | null {
  const tok = tokens(src.slice(0, cursor)).at(-1);
  if (tok?.kind !== "term" || tok.to !== cursor) return null;
  let text = tok.text;
  let from = tok.from;
  while (text.startsWith("-") || text.startsWith("!")) {
    text = text.slice(1);
    from++;
  }
  if (text === "" || text.startsWith('"')) return null;
  const m = FIELD.exec(text);
  if (m === null) {
    const typed = text.toLowerCase();
    if (!/^[a-z][a-z0-9_.-]*$/.test(typed)) return null;
    const options: Suggestion[] = [];
    const seen = new Set<string>();
    const offer = (name: string, detail: string) => {
      if (seen.has(name)) return;
      seen.add(name);
      options.push({ label: `${name}:`, insert: `${name}:`, detail });
    };
    for (const pass of [0, 1]) {
      for (const f of catalogue.fields) {
        // a field's short name first, where it has one
        const name = [...(f.aliases ?? []), f.id].find((n) => (pass === 0 ? n.startsWith(typed) : n.includes(typed)));
        if (name !== undefined) offer(name, f.title);
      }
      if (pass === 0) {
        if ("has".startsWith(typed)) offer("has", "the field is there, or hardware of a kind");
        if ("no".startsWith(typed)) offer("no", "the field is empty, or no hardware of a kind");
        if ("text".startsWith(typed)) offer("text", "search the statements and notes");
      }
    }
    return options.length === 0 ? null : { from, to: cursor, options: options.slice(0, limit) };
  }
  const name = (m[1] ?? "").toLowerCase();
  const op = m[2] ?? ":";
  const rest = text.slice(m[0].length);
  const parts = splitValues(rest);
  const last = parts.at(-1) ?? "";
  const valueFrom = cursor - last.length;
  const typed = unquote(last).toLowerCase();
  if (name === "has" || name === "no") {
    const options: Suggestion[] = [];
    for (const [key, h] of catalogue.has) {
      if (key.startsWith(typed)) options.push({ label: key, insert: key, detail: h.doc });
    }
    for (const f of catalogue.fields) {
      if (f.id.startsWith(typed) && !catalogue.has.has(f.id) && f.lazy !== true) {
        options.push({ label: f.id, insert: f.id, detail: f.title });
      }
    }
    return options.length === 0 ? null : { from: valueFrom, to: cursor, options: options.slice(0, limit) };
  }
  const def = catalogue.get(name);
  if (def === undefined || def.lazy === true || (op !== ":" && op !== "=" && op !== "!=")) return null;
  // a number or a date is typed, not picked
  if (def.type === "number" || def.type === "date") return null;
  const options: Suggestion[] = [];
  const rest2: Suggestion[] = [];
  for (const { value, count } of fieldValues(def, rows)) {
    const label = def.labels?.[value];
    // a label is shown beside the value when it adds something (an item's name; not `upp — UPP`)
    const shown = label !== undefined && label.toLowerCase() !== value.toLowerCase() ? `${value} — ${label}` : value;
    const s = { label: shown, insert: quote(value), detail: String(count) };
    const lower = value.toLowerCase();
    if (lower.startsWith(typed)) options.push(s);
    else if (lower.includes(typed) || (label ?? "").toLowerCase().includes(typed)) rest2.push(s);
  }
  const both = [...options, ...rest2].slice(0, limit);
  // nothing to offer when the only value left is already written
  if (both.length === 0 || (both.length === 1 && both[0]?.insert === last)) return null;
  return { from: valueFrom, to: cursor, options: both };
}
