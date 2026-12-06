// SPDX-License-Identifier: MPL-2.0
// A dropped file a firmware package's: the build's picker's kinds, and those only a package has.

import { describe, expect, it } from "vitest";

import { isPackageFile, onlyPackageFile } from "./packageDrop";

describe("a dropped file a firmware package's", () => {
  it("is an installer, a product file or an archive of them, by its name's end", () => {
    for (const f of ["setup.EXE", "6220.pm", "pack.zip", "pack.7z", "pack.rar"]) expect(isPackageFile(f), f).toBe(true);
    for (const f of ["game.jar", "phone.nor", "notes.txt"]) expect(isPackageFile(f), f).toBe(false);
  });

  it("goes to a build wherever it is dropped only where nothing else holds it (an installer, a product file)", () => {
    expect(onlyPackageFile("setup.exe")).toBe(true);
    expect(onlyPackageFile("6220.PM")).toBe(true);
    // an archive may be an exported phone or content: it goes by what it holds
    expect(onlyPackageFile("pack.zip")).toBe(false);
  });
});
