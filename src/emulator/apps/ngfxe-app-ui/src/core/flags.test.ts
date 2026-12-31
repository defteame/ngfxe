// SPDX-License-Identifier: MPL-2.0
// The app's feature flags resolved: the order, the aliases, who may override what where, values skipped, the host
// switches (the Rust's `flags::switches`, case for case), and the Page flag (the registry's kill switch) both ways.

import { FAMILIES, familyOfProduct, FLAGS, type EnvFile } from "@ngfxe/core";
import { afterEach, describe, expect, it } from "vitest";

import { appleBrowser } from "../shared/lib/browser";
import {
  asked,
  flagOf,
  hostSwitches,
  overridden,
  parseText,
  pageFlags,
  resolveFlags,
  secondCoreAsked,
  secondCoreOn,
  setPage,
  type Flags,
} from "./flags";

const env = (overrides: "any" | "listed", flags: EnvFile["flags"] = {}): EnvFile => ({
  schema: "ngfxe.env/1",
  env: overrides === "any" ? "dev" : "prod",
  public: false,
  overrides,
  flags,
});

describe("the flags", () => {
  afterEach(() => {
    setPage(null, resolveFlags("", null, null));
  });

  it("are the registry's defaults with nothing said", () => {
    const f = resolveFlags("", null, null);
    for (const x of FLAGS) {
      expect(f[x.key as keyof Flags]).toEqual({ value: x.value.default, source: "default" });
    }
    expect(Object.isFrozen(f) && Object.isFrozen(f["dsp.xlat"])).toBe(true);
    expect(overridden(f)).toBe(false);
  });

  it("resolve the address over this browser over the environment over the default", () => {
    const e = env("any", { "images.premade": false });
    expect(resolveFlags("", e, null)["images.premade"]).toEqual({ value: false, source: "env" });
    // images.premade may be overridden by nobody: the environment's stands
    expect(resolveFlags("?flag.images.premade=on", e, { "images.premade": true })["images.premade"].source).toBe("env");
    const stored = { "dsp.xlat_maker": "rounds" };
    expect(resolveFlags("", e, stored)["dsp.xlat_maker"]).toEqual({ value: "rounds", source: "browser" });
    expect(resolveFlags("?xlatmaker=warm0", e, stored)["dsp.xlat_maker"]).toEqual({
      value: "warm0",
      source: "address",
    });
    // the general form after the alias
    expect(resolveFlags("?xlatmaker=warm0&flag.dsp.xlat_maker=off", e, stored)["dsp.xlat_maker"].value).toBe("off");
    expect(overridden(resolveFlags("?xlat=off", e, null))).toBe(true);
  });

  it("read today's addresses as before: the aliases", () => {
    const f = resolveFlags(
      "?xlat=off&xlatring=off&secondcore=off&mcuxlat=on&trace-ports=on&measure&core=mock&xlatmakers=3",
      null,
      null,
    );
    expect(f["dsp.xlat"].value).toBe(false);
    expect(f["dsp.xlat_ring"].value).toBe(false);
    expect(f["core.second"].value).toBe("off");
    expect(f["mcu.xlat"].value).toBe("on");
    expect(f["debug.trace_ports"].value).toBe(true);
    expect(f["debug.measure"].value).toBe(true);
    expect(f["debug.core"].value).toBe("mock");
    expect(f["dsp.xlat_makers"].value).toBe(3);
  });

  it("have a second core in a computer's Chromium and not in an unknown browser, unless it is asked for by name", () => {
    const on = (search: string, chromium: boolean) =>
      secondCoreOn(resolveFlags(search, null, null), chromium, false, null);
    expect([on("", true), on("", false)]).toEqual(["chromium", "other"]);
    expect([on("?secondcore=on", true), on("?secondcore=on", false)]).toEqual([true, true]);
    expect([on("?secondcore=off", true), on("?secondcore=off", false)]).toEqual([false, false]);
    // one part of a phone that has two
    expect([on("?secondcore=modem", false), on("?secondcore=engine", true)]).toEqual(["modem", "engine"]);
    // so many threads, in every browser
    expect(["1", "2", "3", "4"].map((n) => on(`?secondcore=${n}`, true))).toEqual([1, 2, 3, "chromium"]);
    expect(["1", "2", "3", "4"].map((n) => on(`?secondcore=${n}`, false))).toEqual([1, 2, 3, "other"]);
  });

  it("are asked for where a person switched them on: in the address or in this browser", () => {
    const by = (search: string, e: EnvFile | null, stored: Record<string, unknown> | null) =>
      asked(resolveFlags(search, e, stored), "core.second");
    // on by default, or by the environment: nobody asked
    expect([by("", null, null), by("", env("any", { "core.second": true }), null)]).toEqual([false, false]);
    expect([by("?secondcore=on", null, null), by("", null, { "core.second": true })]).toEqual([true, true]);
    expect([by("?secondcore=off", null, null), by("", null, { "core.second": false })]).toEqual([false, false]);
    expect([by("?secondcore=engine", null, null), by("", null, { "core.second": "off" })]).toEqual([true, false]);
  });

  it("have no second core to speak of where one thread was asked for", () => {
    const by = (search: string) => secondCoreAsked(resolveFlags(search, null, null));
    expect(["", "?secondcore=1", "?secondcore=off"].map(by)).toEqual([false, false, false]);
    expect(["?secondcore=on", "?secondcore=2", "?secondcore=3"].map(by)).toEqual([true, true, true]);
  });

  it("leave a second core on Android to the phone's family, unless it is asked for by name", () => {
    const on = (search: string, chromium: boolean) =>
      secondCoreOn(resolveFlags(search, null, null), chromium, true, null);
    expect([on("", true), on("", false)]).toEqual(["android", "other"]);
    expect([on("?secondcore=on", true), on("?secondcore=on", false)]).toEqual([true, true]);
    expect([on("?secondcore=off", true), on("?secondcore=off", false)]).toEqual([false, false]);
  });

  it("leave it to the family in Safari, in Firefox and on an iPhone or iPad too", () => {
    for (const place of ["safari", "firefox", "ios"] as const) {
      const on = (search: string) => secondCoreOn(resolveFlags(search, null, null), false, false, place);
      expect([on(""), on("?secondcore=on"), on("?secondcore=off")]).toEqual([place, true, false]);
    }
  });

  it("give the 9500 and the 7710 a second worker in a Mac's Safari, not on an iPhone or an iPad", () => {
    const webkit = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
    const safari = `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${webkit} Version/26.2 Safari/605.1.15`;
    const iphone = `Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) ${webkit} Version/26.2 Mobile/15E148`;
    const given = (product: string, userAgent: string, maxTouchPoints: number) => {
      const place = secondCoreOn(
        resolveFlags("", null, null),
        false,
        false,
        appleBrowser({ userAgent, maxTouchPoints }),
      );
      const of = FAMILIES.find((f) => f.name === familyOfProduct(product));
      return of?.secondIn.some((p) => p === place);
    };
    for (const product of ["RA-2", "RM-12"]) {
      expect(given(product, safari, 0)).toBe(true);
      // an iPad asks for a computer's pages and calls itself a Mac: its touch points tell
      expect(given(product, safari, 5)).toBe(false);
      expect(given(product, iphone, 5)).toBe(false);
      expect(given(product, iphone.replace("iPhone;", "iPad;"), 5)).toBe(false);
    }
    // the 6230 has one there as before, the 7610 and the 6600 none
    expect([given("RH-12", safari, 0), given("RH-12", safari, 5)]).toEqual([true, false]);
    expect([given("RH-51", safari, 0), given("NHL-10", safari, 0)]).toEqual([false, false]);
  });

  it("pass over a value that is not the flag's, and an unknown key", () => {
    const f = resolveFlags("?xlat=maybe&xlatmakers=0&core=other&flag.no.such=1", env("any", { "no.such": true }), {
      "dsp.xlat": "off",
    });
    expect(f["dsp.xlat"]).toEqual({ value: true, source: "default" });
    expect(f["dsp.xlat_makers"].source).toBe("default");
    expect(f["debug.core"].value).toBe("wasm");
    const makers = flagOf("dsp.xlat_makers");
    expect(makers && parseText(makers, "2.5")).toBeUndefined();
  });

  it("let prod's address set what anyone may, and not what only local and dev may", () => {
    const prod = env("listed");
    const f = resolveFlags("?xlat=off&links=ws://127.0.0.1:8432&images=https://x.test/", prod, null);
    expect(f["dsp.xlat"].source).toBe("address");
    expect(f["debug.links"].source).toBe("default");
    expect(f["debug.images"].source).toBe("default");
    const dev = resolveFlags("?links=ws://127.0.0.1:8432", env("any"), null);
    expect(dev["debug.links"]).toEqual({ value: "ws://127.0.0.1:8432", source: "address" });
  });

  it("make the core's host switches as the Rust does", () => {
    expect(hostSwitches(resolveFlags("", null, null))).toEqual({ speed: [], log: [] });
    const s = hostSwitches(resolveFlags("?xlat=off&mcuxlat=off&trace-ports=on&store=memory", null, null));
    // the host's log switch rides apart from the node's speed switches: the host's log, never the node's
    expect(s).toEqual({ xlat: false, speed: [{ name: "mcu-xlat", on: false }], log: ["trace-ports"] });
  });

  it("are the page's, fixed when it starts", () => {
    expect(pageFlags()["images.premade"].value).toBe(true);
    setPage(env("any"), resolveFlags("?core=demo", env("any"), null));
    expect(pageFlags()["debug.core"].value).toBe("demo");
  });
});
