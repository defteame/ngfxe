// SPDX-License-Identifier: MPL-2.0
// A firmware off the image list spelled as the list spells it: a phone's, whether or not its image is here, and an
// image started by its key.

import { describe, expect, it } from "vitest";

import { DEMO_SUPPORT } from "../core/mock";
import type { ImageCard, Library, PhoneCard } from "../core/types";
import { unbroken } from "../model/library/models";
import { phoneFirmware } from "./phones";
import { nameOf } from "./store";

const IMAGE = "dies/rh20-v0407-bare/r3/final.nor";

/** A flash image of a version no build registers, built here: the phone spells it `V a4.07`. */
const image = { key: IMAGE, model: "6220 (RH-20)", build: "rh20-v0407-bare", firmware: "V a4.07" } as ImageCard;

const phone = (img: string | null) =>
  ({ key: "phone:a", name: "Everyday", model: "6220 (RH-20)", firmware: "V a4.07", image: img }) as PhoneCard;

const library = (phones: PhoneCard[]) => ({ phones, images: [image] }) as unknown as Library;

describe("a firmware off the image list", () => {
  it("is spelled as the list spells it, a phone's whether or not its image is here, its version never split", () => {
    const here = phone(IMAGE);
    expect(phoneFirmware({ library: library([here]), support: DEMO_SUPPORT }, here)).toBe("V 04.07");
    const gone = phone(null);
    expect(phoneFirmware({ library: library([gone]), support: DEMO_SUPPORT }, gone)).toBe("V 04.07");
  });

  it("keeps each version in words whole on its line: its V joined to the number, the phone's own spelling too", () => {
    expect(unbroken("demo board — Demo phone V 01.00")).toBe("demo board — Demo phone V 01.00");
    expect(unbroken("V a4.07 12-03-04")).toBe("V a4.07 12-03-04");
    // a V that starts no version is left as it is
    expect(unbroken("V for the volume, VAT 20 %")).toBe("V for the volume, VAT 20 %");
  });

  it("names an image started by its key by its model and that spelling", () => {
    expect(nameOf(library([]), IMAGE, DEMO_SUPPORT)).toBe("6220 (RH-20) V 04.07");
  });
});
