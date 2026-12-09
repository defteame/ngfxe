// SPDX-License-Identifier: MPL-2.0
// The studio's words over the engine's DTOs, the hex rows' cells, the go-to's reading and the keys by host.

import { describe, expect, it } from "vitest";

import type { DieReport, NodeRecord, OutcomeDto, HexSpan } from "@ngfxe/fw-studio-client";

import {
  dieLine,
  hex8,
  hexRow,
  human,
  integrityBadge,
  lastSegment,
  originText,
  outcomeText,
  rowAddress,
  sizeText,
  spanAt,
  spanWords,
  textOf,
  verdictText,
} from "./format";
import { keyAction, shortcutText } from "./keys";
import humanSizes from "../../../ngfxe-fw-studio/tests/human-sizes.json" with { type: "json" };

/** The size words both twins say (`paths::human`, `human`). */
const HUMAN_SIZES = humanSizes as [number, string][];

const key = (code: string, k: string, m: Partial<{ ctrl: boolean; alt: boolean; shift: boolean }> = {}) => ({
  code,
  key: k,
  ctrlKey: m.ctrl ?? false,
  metaKey: false,
  altKey: m.alt ?? false,
  shiftKey: m.shift ?? false,
});

describe("the studio's words", () => {
  it("says sizes in the kit's units, addresses and paths", () => {
    for (const [n, words] of HUMAN_SIZES) expect(human(n)).toBe(words);
    // each figure kept with its unit on one line
    expect(sizeText(16 << 20)).toBe("16.0\u00a0MiB (16,777,216\u00a0bytes)");
    expect(hex8(0x1800000)).toBe("0x01800000");
    expect(lastSegment("D:\\f\\x.exe!/@overlay!/Disk1/@is/mcu.bin")).toBe("mcu.bin");
    expect(lastSegment("final.nor")).toBe("final.nor");
  });

  it("says each outcome's sentence, a recovered TIKU key's among them", () => {
    const o = (x: OutcomeDto) => outcomeText(x);
    expect(o({ kind: "supported" })).toBe("Supported");
    expect(
      o({
        kind: "partial",
        missing: [{ what: "the PPM" }, { what: "x" }],
      }),
    ).toBe("Partial: the PPM; x");
    expect(
      o({ kind: "encrypted", cipher: "tiku", key: "recovered:window-sum", ranges: [{ start: 0x200, end: 0x500 }] }),
    ).toBe("Encrypted: cipher tiku, key recovered:window-sum, 1 range");
    expect(o({ kind: "unsupported", what: "LZX", missing_feature: "lzx" })).toBe(
      "Unsupported: LZX (needs feature lzx)",
    );
    expect(o({ kind: "rejected", guard: "Size" })).toBe("Rejected by Size");
    expect(o({ kind: "unknown" })).toBe("Unknown");
    expect(integrityBadge({ state: "mismatch", checks: [] })).toBe("!");
    expect(integrityBadge({ state: "unverified", checks: [] })).toBe("~");
    expect(verdictText("not-applicable")).toBe("n/a");
    expect(verdictText("fail")).toBe("FAIL");
  });

  it("says where a node's bytes come from and what a die's checks came to", () => {
    const r = {
      origin: { kind: "assembled", parent: "x.exe!/@overlay!/Disk1/data1.cab", offset: 0x40, via: "1 part" },
    } as NodeRecord;
    expect(originText(r)).toBe("assembled at 0x40 via 1 part of data1.cab");
    const d = {
      kind: "die",
      regions: [{}, {}],
      checks: [{ verdict: "pass" }, { verdict: "fail" }, { verdict: "not-applicable" }],
    } as unknown as DieReport;
    expect(dieLine(d)).toEqual({ text: "2 regions · 1 pass, 1 fail", ok: false });
  });

  it("draws a hex row's bytes, holes and the bytes not read yet apart", () => {
    const w = { top: 0, cols: 16, bytes: [0x41, 0x42, 0, 0, 0, 0], marks: "ddhh--", len: 20 };
    const row = hexRow(w, 0);
    expect(row.map((c) => c.text).slice(0, 6)).toEqual(["41", "42", "..", "..", "  ", "  "]);
    expect(
      row
        .map((c) => c.char)
        .join("")
        .slice(0, 6),
    ).toBe("AB    ");
    expect(row[15]?.kind).toBe("missing");
    expect(hexRow(w, 1)[4]?.kind).toBe("none");
    expect(rowAddress(0x1000000, 0x1000000, 1, 16)).toBe("01000010");
    expect(rowAddress(0, 0x1_0000_0000, 0, 16)).toBe("000000000000");
  });
});

describe("the studio's keys", () => {
  it("open, export, close, switch tabs and call the palette, Close a browser's own on Alt+Shift+X", () => {
    expect(keyAction(key("KeyO", "o", { ctrl: true }), false, false)).toEqual({ kind: "open" });
    expect(keyAction(key("KeyE", "e", { ctrl: true }), true, false)).toEqual({ kind: "export" });
    expect(keyAction(key("KeyW", "w", { ctrl: true }), true, false)).toEqual({ kind: "close" });
    expect(keyAction(key("KeyW", "w", { ctrl: true }), false, false)).toBeNull();
    expect(keyAction(key("KeyX", "X", { alt: true, shift: true }), false, false)).toEqual({ kind: "close" });
    expect(keyAction(key("Digit2", "2", { ctrl: true }), false, false)).toEqual({ kind: "tab", tab: "contents" });
    expect(keyAction(key("Digit5", "5", { ctrl: true }), false, false)).toEqual({ kind: "tab", tab: "die" });
    expect(keyAction(key("Digit7", "7", { ctrl: true }), false, false)).toBeNull();
    expect(shortcutText("hex", false)).toBe("Ctrl+4");
    expect(keyAction(key("KeyK", "k", { ctrl: true }), false, true)).toEqual({ kind: "palette" });
    expect(shortcutText("close", false)).toBe("Alt+Shift+X");
    expect(shortcutText("close", true)).toBe("Ctrl+W");
  });

  it("move in the tree only while nothing else has the keyboard", () => {
    expect(keyAction(key("ArrowDown", "ArrowDown"), false, false)).toEqual({ kind: "nav", key: "down" });
    expect(keyAction(key("ArrowRight", "ArrowRight"), true, false)).toEqual({ kind: "nav", key: "right" });
    expect(keyAction(key("Enter", "Enter"), true, false)).toEqual({ kind: "nav", key: "enter" });
    expect(keyAction(key("PageDown", "PageDown"), true, false)).toEqual({ kind: "nav", key: "page_down" });
    expect(keyAction(key("ArrowDown", "ArrowDown"), false, true)).toBeNull();
    expect(keyAction(key("KeyA", "a"), false, false)).toBeNull();
  });
});

describe("what a byte of a phone's image is", () => {
  const data: HexSpan = {
    range: { start: 0x10, end: 0x20 },
    kind: "live",
    words: ["Page 3", "Record 158/73, live", "Data"],
    file: { name: "Image001.jpg", at: 0x100 },
  };

  it("is said from the outermost thing in, with its place in its file", () => {
    expect(spanAt([data], 0x0f)).toBeNull();
    expect(spanAt([data], 0x1f)).toBe(data);
    expect(spanWords(data, 0x12)).toBe("Page 3 › Record 158/73, live › Data › byte 0x2 of 16 › Image001.jpg at 0x102");
    const { file: _, ...unnamed } = data;
    expect(spanWords(unnamed, 0x10)).toBe("Page 3 › Record 158/73, live › Data › byte 0x0 of 16");
  });

  it("reads as text of one byte a character or two, whatever does not print a dot", () => {
    // "Aé" and a direction mark, the high byte first; then a pair never written
    const bytes = [0x00, 0x41, 0x00, 0xe9, 0x20, 0x2e, 0, 0];
    const cells = hexRow({ top: 0, cols: 8, bytes, marks: "ddddddhh", len: 8 }, 0);
    expect(textOf(cells, "ucs2be")).toBe("Aé. ");
    // the other order's are other letters
    expect(textOf(cells, "ucs2le")).toBe("䄀.⸠ ");
    expect(textOf(cells, "ascii")).toBe(".A.. .  ");
    // the last row of a view of odd length
    const short = hexRow({ top: 0, cols: 8, bytes: [0, 0x41, 0], marks: "ddd", len: 3 }, 0);
    expect(textOf(short, "ucs2be")).toBe("A ");
  });
});
