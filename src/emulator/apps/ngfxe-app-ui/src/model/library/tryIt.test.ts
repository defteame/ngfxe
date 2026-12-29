// SPDX-License-Identifier: MPL-2.0
// *Try it*'s rule (`tryIt.ts`), the table's ids and the pages the build writes for them. A synthetic product stands in
// (ZZ-37).

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { familyOfBuild } from "@ngfxe/core";
import { everyModel } from "@ngfxe/core/offered";
import { describe, expect, it } from "vitest";

import type { ImageOfferRow, ImageCard, PhoneCard } from "../../core/types";
import { decideTry, TRY_PHONES, tryFailureWords, type TryFailure, type TryInput } from "./tryIt";
import { isTryId, rememberedKey, tryIdOf, tryPage, tryPhoneOf, tryTable, type TryTable } from "./tryPhones";

const TABLE: TryTable = { zz: { build: "zz37-0100", model: "Test Phone" } };
const ZZ = TABLE.zz ?? null;
const DIE = "dies/zz37-0100/r3/final.nor";

function image(key: string, build: string, more: Partial<ImageCard> = {}): ImageCard {
  return {
    key,
    model: "Test Phone (ZZ-37)",
    product: "ZZ-37",
    board: "zz37-0100",
    revision: "",
    firmware: "V 01.00",
    source: "ready_made",
    size: 16 << 20,
    sha256: "0".repeat(64),
    build,
    used_by: [],
    whole: true,
    why: null,
    ...more,
  };
}

function phone(key: string, img: string | null, more: Partial<PhoneCard> = {}): PhoneCard {
  return {
    key,
    name: key,
    model: "Test Phone (ZZ-37)",
    product: "ZZ-37",
    revision: "",
    board: "zz37-0100",
    firmware: "V 01.00",
    image: img,
    made: 100,
    started: 0,
    snapshots: 0,
    lle: true,
    memory: false,
    why: null,
    ...more,
  };
}

function row(id: string, build: string, action: ImageOfferRow["action"], key: string | null = null): ImageOfferRow {
  return {
    id,
    build,
    firmware: "V 01.00 (01-01-26)",
    revision: "HWID 0100",
    board: "zz37-0100",
    hwid: "0100",
    size: 16 << 20,
    download: 6 << 20,
    made: "2026-01-01T00:00:00Z",
    state: action === "download" ? "not downloaded" : "in the cache",
    note: null,
    notes: "",
    fits: true,
    action,
    key,
  };
}

const input = (more: Partial<TryInput>): TryInput => ({
  phone: ZZ,
  phones: [],
  images: [],
  remembered: null,
  service: { kind: "unasked" },
  ...more,
});

describe("Try it's rule", () => {
  it("knows the ids of its table, and no other (nor an object's own names)", () => {
    expect(tryPhoneOf(TABLE, "zz")).toEqual({ build: "zz37-0100", model: "Test Phone" });
    expect(tryPhoneOf(TABLE, "nosuch")).toBeNull();
    expect(tryPhoneOf(TABLE, "toString")).toBeNull();
    expect(decideTry(input({ phone: null }))).toEqual({ kind: "fail", failure: { kind: "unknown" } });
  });

  it("opens the phone it made, while it is here and can start", () => {
    const phones = [phone("phone:a", DIE, { started: 500 }), phone("phone:mine", DIE)];
    const images = [image(DIE, "zz37-0100")];
    expect(decideTry(input({ phones, images, remembered: "phone:mine" }))).toEqual({
      kind: "open",
      phone: "phone:mine",
    });
    // gone, or no longer able to start: the most recent phone of the build's images that can, else a new one
    expect(decideTry(input({ phones, images, remembered: "phone:gone" }))).toEqual({ kind: "open", phone: "phone:a" });
    const broken = [
      phone("phone:mine", DIE, { why: "its flash image cannot run: cannot be read" }),
      phone("phone:b", DIE),
    ];
    expect(decideTry(input({ phones: broken, images, remembered: "phone:mine" }))).toEqual({
      kind: "open",
      phone: "phone:b",
    });
    expect(decideTry(input({ phones: broken.slice(0, 1), images, remembered: "phone:mine" }))).toEqual({
      kind: "make",
      image: DIE,
    });
  });

  it("opens a phone made from an image of the build, the most recent first, and none of another build", () => {
    const images = [image(DIE, "zz37-0100"), image("dies/zz37-0200/r3/final.nor", "zz37-0200")];
    const phones = [
      phone("phone:old", DIE, { made: 10, started: 20 }),
      phone("phone:new", DIE, { made: 30, started: 0 }),
      phone("phone:other", "dies/zz37-0200/r3/final.nor", { started: 900 }),
      phone("phone:imageless", null, { started: 999 }),
    ];
    expect(decideTry(input({ phones, images }))).toEqual({ kind: "open", phone: "phone:new" });
  });

  it("makes the phone of an image of the build here, one of the registry before the person's own", () => {
    const own = image("images/zz.nor", "zz37-0100", { source: "file" });
    const ready = image(DIE, "zz37-0100");
    expect(decideTry(input({ images: [own, ready] }))).toEqual({ kind: "make", image: DIE });
    expect(decideTry(input({ images: [own] }))).toEqual({ kind: "make", image: "images/zz.nor" });
    // one that cannot run is no phone's image
    const cannot = image(DIE, "zz37-0100", { why: "an image that no longer identifies" });
    expect(decideTry(input({ images: [cannot] }))).toEqual({ kind: "ask" });
  });

  it("asks the image service only when nothing here will do, and downloads the row its model's page lists", () => {
    expect(decideTry(input({}))).toEqual({ kind: "ask" });
    const rows = [
      row("zz37-0200-r3-m2", "zz37-0200", "download"),
      { ...row("zz37-0100-r3-m1", "zz37-0100", "download"), fits: false },
      row("zz37-0100-r3-m2", "zz37-0100", "download"),
    ];
    expect(decideTry(input({ service: { kind: "listed", rows } }))).toEqual({ kind: "fetch", row: "zz37-0100-r3-m2" });
  });

  it("makes the phone of a row already here, and of a phone made from it", () => {
    const rows = [row("zz37-0100-r3-m2", "zz37-0100", "power_on", DIE)];
    // the library has not listed the image yet (its card names no build: the offer's row does)
    expect(decideTry(input({ service: { kind: "listed", rows } }))).toEqual({ kind: "make", image: DIE });
    const phones = [phone("phone:p", DIE)];
    expect(decideTry(input({ phones, service: { kind: "listed", rows } }))).toEqual({ kind: "open", phone: "phone:p" });
  });

  it("never downloads over the person's own image of the firmware", () => {
    const rows = [row("zz37-0100-r3-m2", "zz37-0100", "replace")];
    expect(decideTry(input({ service: { kind: "listed", rows } }))).toEqual({
      kind: "fail",
      failure: { kind: "taken" },
    });
  });

  it("says when there is no image service, when it did not answer, and when it lists no image of the build", () => {
    expect(decideTry(input({ service: { kind: "none" } }))).toEqual({ kind: "fail", failure: { kind: "no-service" } });
    expect(decideTry(input({ service: { kind: "failed", why: "the server answered 503" } }))).toEqual({
      kind: "fail",
      failure: { kind: "unavailable", why: "the server answered 503" },
    });
    const rows = [row("zz37-0200-r3-m2", "zz37-0200", "download")];
    expect(decideTry(input({ service: { kind: "listed", rows } }))).toEqual({
      kind: "fail",
      failure: { kind: "none" },
    });
    expect(decideTry(input({ service: { kind: "listed", rows: [] } }))).toEqual({
      kind: "fail",
      failure: { kind: "none" },
    });
  });

  it("says each ending in calm words, with Try again where another try may help", () => {
    const said = (f: TryFailure) => tryFailureWords(f, "Test Phone", "in this browser");
    const all: [TryFailure, { title: string; text: string; again: boolean }][] = [
      [
        { kind: "unknown" },
        { title: "No phone to try at this link", text: "The link names no phone ngfxe can try.", again: false },
      ],
      [
        { kind: "no-service" },
        {
          title: "The Test Phone isn't ready to try here",
          text: "No registry here: use your own firmware, in All phones.",
          again: false,
        },
      ],
      [
        { kind: "unavailable", why: "x" },
        { title: "Can't get the Test Phone right now", text: "The registry didn't answer.", again: true },
      ],
      [
        { kind: "none" },
        {
          title: "The Test Phone isn't ready to try yet",
          text: "No Test Phone flash image in the registry yet.",
          again: false,
        },
      ],
      [
        { kind: "taken" },
        {
          title: "Your own Test Phone firmware is in this browser",
          text: "Nothing was changed. Choose on the Test Phone's page.",
          again: false,
        },
      ],
      [
        { kind: "download", why: "the server answered 500" },
        { title: "The Test Phone's firmware didn't download", text: "The server answered 500.", again: true },
      ],
      [
        { kind: "stalled" },
        { title: "The Test Phone's firmware stopped downloading", text: "No progress for a minute.", again: true },
      ],
      [
        { kind: "make", why: "no room" },
        { title: "Couldn't make the Test Phone", text: "No room.", again: true },
      ],
      [
        { kind: "start", why: "no answer." },
        { title: "The Test Phone didn't start", text: "No answer.", again: true },
      ],
    ];
    for (const [f, words] of all) {
      expect(said(f)).toEqual(words);
      expect(said(f).text).not.toMatch(/\.\./);
    }
    expect(tryFailureWords({ kind: "unknown" }, null, "").title).toBe("No phone to try at this link");
  });

  it("names a phone by its number, with the latest firmware the factory makes an image of", () => {
    const build = (id: string, firmware: string, die = "00") => ({ build: id, firmware, die });
    const zz = [build("zz37-0408", "V 04.08"), build("zz37-1002", "V 10.02(07)"), build("zz37-0634", "V 06.34")];
    const models = [
      { model: "Test 37i Communicator", builds: [...zz, build("zz37-1100", "V 11.00", "")] },
      { model: "Test Phone", builds: zz },
      { model: "Test 38", builds: [build("zz38-0100", "V 01.00", "")] },
      { model: "Test 39", builds: [build("zz39-v5.9.0", "V 5.9.0"), build("zz39-v5.10.0", "V 5.10.0")] },
    ];
    expect(tryTable(models)).toEqual({
      "37i": { build: "zz37-1002", model: "Test 37i Communicator" },
      "39": { build: "zz39-v5.10.0", model: "Test 39" },
    });
    expect([tryIdOf("Test 37I"), tryIdOf("Test Phone"), tryIdOf("Test 3/7")]).toEqual(["37i", null, null]);
  });

  it("opens every phone whose pre-built image a hosted site lists", () => {
    // a table of `deploy/images/listings.toml` is a build's, with the sites that list its image
    const file = join(import.meta.dirname, "../../../../../../../deploy/images/listings.toml");
    const listed = [...readFileSync(file, "utf8").matchAll(/^\[builds\."?([^"\]]+)"?\]$([^[]*)/gm)];
    const models = everyModel();
    for (const site of ["dev", "prod"]) {
      const builds = listed.filter(([, , of]) => new RegExp(`^${site} = true$`, "m").test(of ?? "")).map(([, b]) => b);
      expect(builds.length, site).toBeGreaterThan(0);
      for (const build of builds) {
        const model = models.find((m) => m.builds.some((b) => b.build === build))?.model ?? "";
        const phone = tryPhoneOf(TRY_PHONES, tryIdOf(model) ?? "");
        // the address opens the model's latest: where the site lists an older one alone, it would find no image
        expect(phone?.model, build).toBe(model);
        expect(builds, `${site}: ${model}`).toContain(phone?.build);
      }
    }
    // no two phones share an address
    expect(Object.keys(TRY_PHONES)).toHaveLength(models.filter((m) => m.builds.some((b) => b.die !== "")).length);
    // a page that does not offer a phone's family opens none by it: the store asks this
    for (const { model, build } of Object.values(TRY_PHONES))
      expect(models.find((m) => m.model === model)?.builds.some((b) => b.build === build)).toBe(true);
    expect(Object.values(TRY_PHONES).some((p) => familyOfBuild(p.build) !== null)).toBe(true);
  });

  it("has ids an address can carry, a page for each, and a key to remember its phone by", () => {
    for (const [id, p] of Object.entries(TRY_PHONES)) {
      expect(isTryId(id)).toBe(true);
      expect(p.build).toMatch(/^[a-z0-9][a-z0-9.-]*$/);
      const page = tryPage(id);
      expect(page).toContain(`<meta http-equiv="refresh" content="0; url=../../?try=${id}">`);
      expect(page).toContain(`<a href="../../?try=${id}">`);
      // no script: the site's policy allows none inline
      expect(page).not.toMatch(/<script/i);
      // dark while it sends the browser on, whatever the system's (no choice to read: no script)
      expect(page).toContain('<meta name="color-scheme" content="dark">');
    }
    expect(isTryId("Nope/../x")).toBe(false);
    expect(isTryId("")).toBe(false);
    expect(rememberedKey("zz")).toBe("ngfxe.try.zz");
  });
});
