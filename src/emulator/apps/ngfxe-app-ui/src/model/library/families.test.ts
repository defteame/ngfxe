// SPDX-License-Identifier: MPL-2.0
// The families of models still being brought up, as the library and the gallery meet them: a model's family where the
// page offers it, whether the library holds the family's phones or images (by model, or by the build of an image the
// family's factory made, which today's core lists unidentified), a phone's family, and the family's model's card.

import { describe, expect, it } from "vitest";

import { FAMILIES, familiesOffered, withFamilies } from "@ngfxe/core";
import { MockCore } from "@ngfxe/core/mock";

import { offeredFamilies } from "../../core/family";
import { resolveFlags } from "../../core/flags";
import { DEMO_SUPPORT } from "../../core/mock";
import type { ImageCard, Library, PhoneCard } from "../../core/types";
import { guideFacts, partText, quickGuide } from "../guide/quickGuide";
import {
  elsewhere,
  familyHeld,
  familyModel,
  familyOfPhone,
  familyOfferedFor,
  isEarly,
  inAndroid,
  readBy,
  unjudged,
  whyNot,
} from "./families";
import { modelChip, modelsOf, modelSummary, notOffered, offers } from "./models";

const FAMILY = FAMILIES[0]?.name ?? "";
const TABLE = FAMILIES[0]?.table ?? { models: [], forms: [] };
const PRODUCT = TABLE.models[0]?.product ?? "";
const BUILD = TABLE.models[0]?.builds[0]?.build ?? "";
const BOARD = TABLE.models[0]?.revisions[0]?.board ?? "";

const image = (key: string, product: string, build: string): ImageCard =>
  ({ key, product, build, model: "", why: product === "" ? "cannot run" : null }) as unknown as ImageCard;
const phone = (key: string, product: string, img: string | null, board = ""): PhoneCard =>
  ({ key, product, image: img, name: key, model: "", board }) as unknown as PhoneCard;
const lib = (images: ImageCard[], phones: PhoneCard[]): Library =>
  ({ images, phones, panels: [...images, ...phones].map((c) => [c.key, {}]) }) as unknown as Library;

describe("the families of models still being brought up", () => {
  it("name a model's family only where the page offers it", () => {
    expect(FAMILY).not.toBe("");
    expect(familyOfferedFor(PRODUCT, [FAMILY])).toBe(FAMILY);
    expect(familyOfferedFor(PRODUCT, [])).toBeNull();
    expect(familyOfferedFor("RH-20", [FAMILY])).toBeNull();
    expect(familyOfferedFor(null, [FAMILY])).toBeNull();
    expect(isEarly(PRODUCT)).toBe(true);
    expect(isEarly("RH-20")).toBe(false);
  });

  it("are left out of the count of the phones the Android app runs, which carries the factory's own table alone", async () => {
    const { models } = await new MockCore({ macos: false }).firmware();
    expect(models.length).toBeGreaterThan(0);
    expect(inAndroid(models)).toBe(models.length);
    const all = [...models, ...FAMILIES.flatMap((f) => f.table.models)];
    expect(all.length).toBeGreaterThan(models.length);
    expect(inAndroid(all)).toBe(models.length);
  });

  it("have why they do not run from their own module alone", () => {
    const card = { product: PRODUCT, why: "cannot run" };
    // listed by today's module or another family's: not that core's to judge
    expect(whyNot(card, { families: [FAMILY], family: null })).toBeNull();
    expect(elsewhere(card, { families: [FAMILY], family: null })).toBe(true);
    // listed by its own, or on a page that does not offer it: as that core says
    expect(whyNot(card, { families: [FAMILY], family: FAMILY })).toBe("cannot run");
    expect(whyNot(card, { families: [], family: null })).toBe("cannot run");
    expect(whyNot({ product: "RH-20", why: "cannot run" }, { families: [FAMILY], family: FAMILY })).toBe("cannot run");
    // one the core's table does not list is not in this version
    expect(notOffered(DEMO_SUPPORT, PRODUCT)).toBe(true);
    expect(notOffered(withFamilies(DEMO_SUPPORT, [FAMILY]), PRODUCT)).toBe(false);
    expect(notOffered(DEMO_SUPPORT, "RH-20")).toBe(false);
  });

  it("reach Home and the quick guide where their family's flag is on, every model of every family", () => {
    const apart = FAMILIES.flatMap((f) => f.table.models);
    const released = familiesOffered((flag) => flag === "models.early").flatMap((f) => f.table.models);
    expect(released.map((m) => m.model)).toEqual([
      "Nokia 6230",
      "Nokia 6600",
      "Nokia 7610",
      "Nokia 7710",
      "Nokia 9500 Communicator",
    ]);
    const shown = (address: string) => {
      const offered = offeredFamilies(resolveFlags(address, null, null), false);
      const support = withFamilies(DEMO_SUPPORT, offered);
      const home = modelsOf({ support, images: { catalog: null }, library: null });
      const guide = quickGuide(guideFacts(support, [], "browser", "Ctrl+K"))
        .map(partText)
        .join("\n");
      return apart.map((m) => ({
        home: home.some((o) => o.product === m.product),
        guide: guide.includes(m.model.replace("Nokia ", "")),
        family: familyOfferedFor(m.product, offered) !== null,
      }));
    };
    const where = (on: (m: (typeof apart)[number]) => boolean) =>
      apart.map((m) => ({ home: on(m), guide: on(m), family: on(m) }));
    // of itself, the released phones; one of a family with none in a release yet where it is switched on
    expect(shown("")).toEqual(where((m) => released.includes(m)));
    expect(shown("?flag.models.next=on")).toEqual(where(() => true));
    expect(shown("?flag.models.early=off")).toEqual(where(() => false));
  });

  it("find the family's phones and images by model, or by the build its factory made", () => {
    expect(familyHeld(lib([], []), FAMILY)).toBe(false);
    expect(familyHeld(lib([image("a", "RH-20", "rh20-0408")], []), FAMILY)).toBe(false);
    expect(familyHeld(lib([image("a", PRODUCT, BUILD)], []), FAMILY)).toBe(true);
    // today's core lists the family's image unidentified, its build from its stamp
    const unknown = lib([image("dies/x/r1/final.nor", "", BUILD)], [phone("phone:p", "", "dies/x/r1/final.nor")]);
    expect(familyHeld(unknown, FAMILY)).toBe(true);
    expect(familyOfPhone(unknown, "phone:p", [FAMILY])).toBe(FAMILY);
    expect(familyOfPhone(unknown, "phone:p", [])).toBeNull();
    expect(familyOfPhone(lib([], [phone("phone:q", PRODUCT, null)]), "phone:q", [FAMILY])).toBe(FAMILY);
    expect(familyOfPhone(lib([], [phone("phone:r", "RH-20", null)]), "phone:r", [FAMILY])).toBeNull();
  });

  it("are offered where the core's table lists their models, and not before it is known", () => {
    const today = { ...TABLE, models: TABLE.models.map((m) => ({ ...m, product: "RH-20" })) };
    expect(offers(TABLE, PRODUCT)).toBe(true);
    expect(offers(today, PRODUCT)).toBe(false);
    expect(offers(today, "RH-20")).toBe(true);
    expect(offers(null, PRODUCT)).toBe(false);
    expect(offers(null, "RH-20")).toBe(true);
  });

  it("find a phone brought in by the board it was made as, its image not here", () => {
    expect(BOARD).not.toBe("");
    // as today's core lists it: no model, no image here, the board its record names
    const brought = lib([], [phone("phone:b", "", null, BOARD)]);
    expect(familyHeld(brought, FAMILY)).toBe(true);
    expect(familyOfPhone(brought, "phone:b", [FAMILY])).toBe(FAMILY);
    expect(familyOfPhone(brought, "phone:b", [])).toBeNull();
    const today = lib([], [phone("phone:t", "", null, "rh20-0901")]);
    expect(familyHeld(today, FAMILY)).toBe(false);
    expect(familyOfPhone(today, "phone:t", [FAMILY])).toBeNull();
  });

  it("are not judged by what another module's core said of them", () => {
    const why = "The 6230 isn't available in this version of ngfxe yet.";
    const mine = { ...phone("phone:p", PRODUCT, "a"), why };
    const today = { ...phone("phone:t", "RH-20", null), why: "its flash image is gone" };
    const listed = lib([{ ...image("a", PRODUCT, BUILD), why }], [mine, today]);
    const now = unjudged(listed, FAMILY);
    expect(now.phones.map((p) => p.why)).toEqual([null, "its flash image is gone"]);
    expect(now.images.map((i) => i.why)).toEqual([null]);
    expect(unjudged(listed, null)).toBe(listed);
    // nor read by it: its module's own listing is waited for
    expect(readBy(listed, "phone:p", FAMILY, null)).toBe(false);
    expect(readBy(now, "phone:p", FAMILY, FAMILY)).toBe(false);
    expect(readBy(now, "a", FAMILY, FAMILY)).toBe(false);
    expect(now.panels.map(([key]) => key)).toEqual(["phone:t"]);
    expect(readBy(listed, "phone:p", FAMILY, FAMILY)).toBe(true);
    expect(readBy(null, "phone:p", FAMILY, FAMILY)).toBe(false);
  });

  it("word the family by its model's name", () => {
    expect(familyModel(TABLE, FAMILY)).toBe(TABLE.models[0]?.model);
    expect(familyModel(null, FAMILY)).toBe(TABLE.models[0]?.model);
    expect(familyModel(null, "none")).toBe("none");
    for (const { name, table } of FAMILIES)
      for (const m of table.models) expect(familyModel(null, name, m.product)).toBe(m.model);
    expect(familyModel(null, FAMILY, "RH-20")).toBe(TABLE.models[0]?.model);
  });

  it("show the family's model on its card as any other", () => {
    const [o] = modelsOf({ support: TABLE, images: { catalog: null }, library: null });
    if (!o) throw new Error("no model");
    expect(modelChip(o)).toEqual({ text: "Build your own", tone: "build" });
    expect(modelSummary(o)).toBe("Build your own");
  });
});
