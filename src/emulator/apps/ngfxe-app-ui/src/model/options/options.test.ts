// SPDX-License-Identifier: MPL-2.0
// The options' check says the core's words: the generated cases (`@ngfxe/core/options-cases.json`, made by `cargo xtask
// gen ts` from `PhoneOptions::check`) replayed against the Rust check's answers. What only a page can be given (a
// charge that is no whole number) is its own.

import { DEFAULT_OPTIONS, MAX_SCALE, SPEECH_CODECS } from "@ngfxe/core";
import generated from "@ngfxe/core/options-cases.json" with { type: "json" };
import { describe, expect, it } from "vitest";

import type { PhoneOptions } from "../../core/types";
import { checkOptions, CODECS, codecValue, codecWords, defaultOptions, listenOk, pinOk } from "./options";

interface Case {
  name: string;
  change: Partial<PhoneOptions>;
  expect: string | null;
}

const CASES = generated.cases as Case[];

describe("the options", () => {
  it("start as the core's defaults, a copy each time", () => {
    const o = defaultOptions();
    expect(o).toEqual(DEFAULT_OPTIONS);
    expect(o).not.toBe(DEFAULT_OPTIONS);
    expect(checkOptions(o)).toBeNull();
  });

  it("are checked in the core's words, case for case", () => {
    expect(CASES.length).toBeGreaterThan(40);
    for (const c of CASES) {
      expect(checkOptions({ ...DEFAULT_OPTIONS, ...c.change }), c.name).toBe(c.expect);
    }
    // the largest screen passes and the next does not; every codec the core names passes
    expect(checkOptions({ ...DEFAULT_OPTIONS, scale: MAX_SCALE })).toBeNull();
    expect(checkOptions({ ...DEFAULT_OPTIONS, scale: MAX_SCALE + 1 })).toBe(`Size: 1× to ${MAX_SCALE}×.`);
    for (const codec of SPEECH_CODECS) expect(checkOptions({ ...DEFAULT_OPTIONS, codec }), codec).toBeNull();
  });

  it("refuse a charge the core's type cannot hold", () => {
    const o = { ...DEFAULT_OPTIONS, battery: "cell" as const };
    expect(checkOptions({ ...o, battery_percent: -1 })).toBe("The battery charge is 0 to 100 %.");
    expect(checkOptions({ ...o, battery_percent: 50.5 })).toBe("The battery charge is 0 to 100 %.");
  });

  it("read listening places and PINs as the check does", () => {
    for (const c of CASES) {
      const place = c.change.fbus_tcp;
      if (place !== undefined && c.change.ir_tcp === undefined) {
        expect(listenOk(place), c.name).toBe(c.expect === null);
      }
      if (c.change.sim === "pin" && c.change.pin !== undefined && Object.keys(c.change).length === 2) {
        expect(pinOk(c.change.pin), c.name).toBe(c.expect === null);
      }
    }
    expect(listenOk("")).toBe(false);
  });
});

describe("a call's codec", () => {
  it("is offered as the core lists them, the default first and kept as none named", () => {
    expect(CODECS.map(([v]) => v)).toEqual(["", ...SPEECH_CODECS.slice(1)]);
    expect(CODECS[0]?.[1]).toBe("FR (default)");
    expect(codecValue(SPEECH_CODECS[0])).toBe("");
    expect(codecValue("efr")).toBe("efr");
  });

  it("is said by its name: an AMR mode by its rate, any other in capitals", () => {
    expect(codecWords("fr")).toBe("FR");
    expect(codecWords("efr")).toBe("EFR");
    expect(codecWords("amr12.2")).toBe("AMR 12.2");
    expect(codecWords("amr4.75", "slow")).toBe("AMR 4.75 (slow)");
    expect(codecWords("hr")).toBe("HR");
  });
});
