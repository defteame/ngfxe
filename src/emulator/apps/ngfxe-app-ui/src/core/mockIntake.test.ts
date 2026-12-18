// SPDX-License-Identifier: MPL-2.0
// The demo core's import judged as the machine's core judges one: an image's name taken, everything else left out in the
// core's words, where it belongs said.

import { CONTENT_OFFERED } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { leftOutWhy } from "./mockIntake";

describe("the demo core's import", () => {
  it("takes a file named as an image, or named nothing", () => {
    for (const name of ["new.nor", "dec.BIN", "flash.fls", "die.img", "image"]) expect(leftOutWhy(name)).toBeNull();
  });

  it("leaves a Java app out with the way to install it, in the core's words", () => {
    expect(leftOutWhy("Poly3D.jar")).toBe("a Java app: install it on a running phone (Phone › Install content…)");
  });

  it("names every kind Install content… offers, and says where a skin and a package go", () => {
    for (const ext of CONTENT_OFFERED) expect(leftOutWhy(`x.${ext}`)).toMatch(/: install it on a running phone/);
    expect(leftOutWhy("demo.ngfxe-skin")).toBe("a skin: import it in the Skin editor (Import…)");
    expect(leftOutWhy("setup.exe")).toMatch(/New from firmware files/);
    expect(leftOutWhy("notes.txt")).toBe("not a flash image");
    expect(leftOutWhy("talk.amr")).toBe("a recording: install it on a running phone (Phone › Install content…)");
  });
});
