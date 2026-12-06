// SPDX-License-Identifier: MPL-2.0
// The studio's words over the engine's DTOs, the hex rows' cells, the go-to's reading and the keys by host.

import { describe, expect, it } from "vitest";

import type { DieReport, NodeRecord, OutcomeDto } from "@ngfxe/fw-studio-client";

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

  it("draws a hex row's bytes, holes, masked bytes and the bytes not read yet apart", () => {
    const w = { top: 0, cols: 16, bytes: [0x41, 0x42, 0, 0, 0, 0], marks: "ddhhm-", len: 20 };
    const row = hexRow(w, 0);
    expect(row.map((c) => c.text).slice(0, 6)).toEqual(["41", "42", "..", "..", "**", "  "]);
    expect(
      row
        .map((c) => c.char)
        .join("")
        .slice(0, 6),
    ).toBe("AB  * ");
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
    expect(keyAction(key("Digit2", "2", { ctrl: true }), false, false)).toEqual({ kind: "tab", tab: "hex" });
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
