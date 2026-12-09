// SPDX-License-Identifier: MPL-2.0
// The studio's words for the engine's facts; OUTCOME_NAMES, INTEGRITY_BADGES and VERDICT_TEXTS are generated from the
// Rust. `human` is the twin of the core's `paths::human`, both held to `ngfxe-fw-studio/tests/human-sizes.json`.

import { INTEGRITY_BADGES, OUTCOME_NAMES, VERDICT_TEXTS } from "@ngfxe/fw-studio-client";
import type { DieReport, HexSpan, IntegrityDto, NodeRecord, OutcomeDto, VerdictDto } from "@ngfxe/fw-studio-client";
import { formatBytes } from "@ngfxe/ui-kit/format";

/** A byte count in binary units, as the core's `paths::human`: `512 B`, `1.5 KiB`, `16.0 MiB`, in tenths, a half
 *  rounded up. `ngfxe-fw-studio/tests/human-sizes.json` holds both to the same vectors. */
export function human(n: number): string {
  const UNITS = ["KiB", "MiB", "GiB", "TiB"];
  if (n < 1024) return `${n} B`;
  let unit = 1024;
  let u = 0;
  while (n >= unit * 1024 && u + 1 < UNITS.length) {
    unit *= 1024;
    u++;
  }
  const tenths = Math.floor((n * 10 + unit / 2) / unit);
  return `${Math.floor(tenths / 10)}.${tenths % 10} ${UNITS[u] ?? "TiB"}`;
}

/** A size and its exact count: `16.0 MiB (16,777,216 bytes)`, each figure kept on its unit's line (a no-break space
 *  between them). */
export function sizeText(n: number): string {
  return `${human(n).replace(" ", "\u00a0")} (${formatBytes(n).replace(" ", "\u00a0")})`;
}

/** "1 request", "3 requests": a count with its noun, never "(s)". */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** `0x01800000`: eight hex digits, upper case. */
export function hex8(n: number): string {
  return `0x${n.toString(16).toUpperCase().padStart(8, "0")}`;
}

/** `0x1A2B`: upper-case hex. */
export function hex(n: number): string {
  return `0x${n.toString(16).toUpperCase()}`;
}

/** The last segment of a VFS path (`paths::last_segment`). */
export function lastSegment(path: string): string {
  const parts = path.split(/[/\\!]/).filter((s) => s.length > 0);
  return parts.at(-1) ?? path;
}

/** An outcome's name (`OutcomeDto::name`). */
function outcomeName(o: OutcomeDto): string {
  return OUTCOME_NAMES[o.kind] ?? o.kind;
}

/** An outcome's sentence, as the CLI says it (`ngfxe_fw_facade::identify::outcome_text`). */
export function outcomeText(o: OutcomeDto): string {
  switch (o.kind) {
    case "partial":
      return `Partial: ${o.missing.map((g) => g.what).join("; ")}`;
    case "encrypted":
      return `Encrypted: cipher ${o.cipher ?? "unknown"}, key ${o.key}, ${count(o.ranges.length, "range")}`;
    case "unsupported":
      return `Unsupported: ${o.what}${o.missing_feature ? ` (needs feature ${o.missing_feature})` : ""}`;
    case "rejected":
      return `Rejected by ${o.guard}`;
    default:
      return outcomeName(o);
  }
}

/** An integrity state's badge (`IntegrityStateDto::badge`). */
export function integrityBadge(i: IntegrityDto): string {
  return INTEGRITY_BADGES[i.state];
}

/** A verdict's short text (`VerdictDto::text`). */
export function verdictText(v: VerdictDto): string {
  return VERDICT_TEXTS[v];
}

/** Where a node's bytes come from: `kind at 0xOFF via V of PARENT`. */
export function originText(r: NodeRecord): string {
  const o = r.origin;
  let s: string = o.kind;
  if (o.offset !== null) s += ` at ${hex(o.offset)}`;
  if (o.via !== null) s += ` via ${o.via}`;
  if (o.parent !== null) s += ` of ${lastSegment(o.parent)}`;
  return s;
}

/** A node kind as Details shows it (lower case). */
export function kindText(r: NodeRecord): string {
  return r.kind.toLowerCase();
}

/** What a die map is: `die` or `MCU image`. */
export function dieKind(d: DieReport): string {
  return d.kind === "die" ? "die" : "MCU image";
}

/** The die line under Details: its regions and its checks' tally. */
export function dieLine(d: DieReport): { text: string; ok: boolean } {
  const pass = d.checks.filter((c) => c.verdict === "pass").length;
  const fail = d.checks.filter((c) => c.verdict === "fail").length;
  return { text: `${count(d.regions.length, "region")} · ${pass} pass, ${fail} fail`, ok: fail === 0 };
}

/** One row of the hex view: `address  xx xx … |text|`, the cells' kinds beside. */
interface HexCell {
  /** The two characters shown: `AB`, `..` (a hole), or blanks (not read yet). */
  text: string;
  /** What it is. */
  kind: "byte" | "hole" | "missing" | "none";
  /** Its offset in the view. */
  offset: number;
  /** Its value, for a byte that shows. */
  byte: number | null;
  /** Its character in the text column. */
  char: string;
}

/** How the text column reads the bytes: one a character, or two (the phones' own text), the high byte first or last. */
export type TextMode = "ascii" | "ucs2be" | "ucs2le";

/** The text column of a row: a character a byte, or one for two bytes; what does not print is a dot. */
export function textOf(cells: readonly HexCell[], mode: TextMode): string {
  if (mode === "ascii") return cells.map((c) => (c.kind === "none" ? "" : c.char)).join("");
  let out = "";
  for (let i = 0; i + 1 < cells.length; i += 2) {
    const [a, b] = [cells[i], cells[i + 1]];
    if (a === undefined || b === undefined || a.kind === "none") break;
    if (a.byte === null || b.byte === null) {
      out += a.byte === null ? a.char : b.char;
      continue;
    }
    const code = mode === "ucs2be" ? a.byte * 256 + b.byte : b.byte * 256 + a.byte;
    const char = String.fromCharCode(code);
    // a letter, a mark, a figure, a sign or a space; never a control, a direction or half of a pair
    out += /^[\p{L}\p{N}\p{P}\p{S} ]$/u.test(char) ? char : ".";
  }
  return out;
}

/** The innermost run that holds view offset `at`. */
export function spanAt(spans: readonly HexSpan[], at: number): HexSpan | null {
  return spans.find((s) => s.range.start <= at && at < s.range.end) ?? null;
}

/** What the byte at view offset `at` is, from the outermost thing in: `Page 3 › Record 158/73, live › Data › byte 0x1A2
 *  of 4251 › Image001.jpg at 0x1A2`. */
export function spanWords(s: HexSpan, at: number): string {
  const within = at - s.range.start;
  return [
    ...s.words,
    `byte ${hex(within)} of ${s.range.end - s.range.start}`,
    ...(s.file === undefined ? [] : [`${s.file.name} at ${hex(s.file.at + within)}`]),
  ].join(" › ");
}

/** The cells of row `row` of a window: `bytes` and `marks` from `top × cols`. */
export function hexRow(
  w: { top: number; cols: number; bytes: number[]; marks: string; len: number },
  row: number,
): HexCell[] {
  const out: HexCell[] = [];
  for (let c = 0; c < w.cols; c++) {
    const offset = row * w.cols + c;
    const i = offset - w.top * w.cols;
    if (offset >= w.len) {
      out.push({ text: "  ", kind: "none", offset, byte: null, char: " " });
      continue;
    }
    const mark = i >= 0 && i < w.marks.length ? w.marks[i] : "-";
    const b = i >= 0 ? (w.bytes[i] ?? 0) : 0;
    switch (mark) {
      case "d":
        out.push({
          text: b.toString(16).toUpperCase().padStart(2, "0"),
          kind: "byte",
          offset,
          byte: b,
          char: b >= 0x20 && b < 0x7f ? String.fromCharCode(b) : ".",
        });
        break;
      case "h":
        out.push({ text: "..", kind: "hole", offset, byte: null, char: " " });
        break;
      default:
        out.push({ text: "  ", kind: "missing", offset, byte: null, char: " " });
    }
  }
  return out;
}

/** A hex row's address: 8 digits, 12 past 4 GiB. */
export function rowAddress(address: number, len: number, row: number, cols: number): string {
  const a = address + row * cols;
  const wide = address + len > 0xffff_ffff;
  return a
    .toString(16)
    .toUpperCase()
    .padStart(wide ? 12 : 8, "0");
}
