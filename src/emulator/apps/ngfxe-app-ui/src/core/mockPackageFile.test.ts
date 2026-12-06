// SPDX-License-Identifier: MPL-2.0
// A package file as the demo core imports one: its own export read back whole, a drawing outside the static profile
// refused in the core's words, a file that is no package said so, and an import's line in the report.

import { describe, expect, it } from "vitest";

import type { Skin5Package } from "@ngfxe/core";

import { createMockCore } from "./mock";
import { svgPackage, svgPictures } from "./mockDemos";
import { profileFault, readPackageFile } from "./mockPackageFile";
import { storedZip } from "./mockZip";
import type { CoreEvents } from "./types";

const enc = new TextEncoder();

/** A package's file of `pkg` and its drawings, stored (in `folder` where one is given). */
function fileOf(pkg: Skin5Package, drawings: Record<string, string>, folder = ""): Uint8Array<ArrayBuffer> {
  return storedZip([
    { name: `${folder}skin.json`, bytes: enc.encode(JSON.stringify(pkg)) },
    ...Object.entries(drawings).map(([name, svg]) => ({ name: `${folder}${name}`, bytes: enc.encode(svg) })),
  ]);
}

/** The SVG demo's drawing with a script before its end. */
function scripted(): Record<string, string> {
  const svg = svgPictures()["front.svg"] ?? "";
  return { "front.svg": svg.replace(/<\/svg>\s*$/, "<script>alert(1)</script></svg>") };
}

describe("a package's file as the demo reads it", () => {
  it("reads a package back whole, its manifest at its root or in one folder", () => {
    for (const folder of ["", "demo-svg/"]) {
      const read = readPackageFile(fileOf(svgPackage(), svgPictures(), folder));
      if (typeof read === "string") throw new Error(read);
      expect(read.pkg.id).toBe("demo-svg");
      expect(read.drawings).toEqual(svgPictures());
    }
  });

  it("refuses a drawing that leaves the static profile, in the core's words", () => {
    const svg = scripted()["front.svg"] ?? "";
    const line = svg.slice(0, svg.indexOf("<script")).split("\n").length;
    expect(readPackageFile(fileOf(svgPackage(), scripted()))).toBe(
      `invalid skin: the picture front.svg holds a \`script\` element (line ${String(line)}): an SVG ` +
        "picture is a static drawing, with no script",
    );
    expect(profileFault('<svg xmlns="http://www.w3.org/2000/svg">\n<rect onclick="x()"/></svg>')).toBe(
      "gives its `rect` (line 2) the event attribute `onclick`: an SVG picture is a static drawing, with no script",
    );
    expect(profileFault('<svg xmlns="http://www.w3.org/2000/svg"><a href="#"/></svg>')).toBe(
      "holds an `a` element (line 1): an SVG picture links nowhere",
    );
    expect(profileFault(svgPictures()["front.svg"] ?? "")).toBeNull();
  });

  it("says a file that is no package so, and a package missing a picture", () => {
    expect(readPackageFile(enc.encode("demo-svg"))).toMatch(/^not a skin: /);
    expect(readPackageFile(storedZip([{ name: "x.txt", bytes: enc.encode("x") }]))).toMatch(/no skin\.json/);
    expect(readPackageFile(fileOf(svgPackage(), {}))).toBe("invalid skin: the picture front.svg is not in the package");
  });
});

describe("the demo core installing a package's file", () => {
  it("installs it as the person's own, said in the report, and opens it with its drawing", async () => {
    const core = createMockCore({ skins: "svg" });
    const mine = { ...svgPackage(), id: "my-drawn", title: "My drawn phone" };
    const lib = new Promise<CoreEvents["skins"]>((ok) => {
      core.on("skins", (l) => {
        if (l.packages.some((p) => p.id === "my-drawn")) ok(l);
      });
    });
    const report = new Promise<CoreEvents["report"]>((ok) => {
      core.on("report", ok);
    });
    const bytes = fileOf(mine, svgPictures());
    core.importFiles([{ file: new File([bytes], "my-drawn.ngfxe-skin"), path: "my-drawn.ngfxe-skin" }], "skins");
    expect((await report).notes).toEqual(["my-drawn.ngfxe-skin: imported “My drawn phone”"]);
    expect((await lib).packages.find((p) => p.id === "my-drawn")?.built_in).toBe(false);
    const row = (await lib).packages.find((p) => p.id === "my-drawn");
    if (!row) throw new Error("not listed");
    const opened = await core.skinOpen(row);
    expect((JSON.parse(opened.manifest) as Skin5Package).title).toBe("My drawn phone");
    expect(Object.keys(opened.pictures)).toEqual(["front.svg"]);
    expect(await core.skinPictureUrl(row, "front.svg")).toMatch(/^data:image\/svg\+xml/);
  });

  it("refuses a drawing with a script, and a built-in package's id, in words", async () => {
    const core = createMockCore({ skins: "svg" });
    const report = new Promise<CoreEvents["report"]>((ok) => {
      core.on("report", ok);
    });
    const files = [
      { name: "x-script.ngfxe-skin", bytes: fileOf({ ...svgPackage(), id: "x-script" }, scripted()) },
      { name: "demo-svg.ngfxe-skin", bytes: fileOf(svgPackage(), svgPictures()) },
    ];
    core.importFiles(
      files.map((f) => ({ file: new File([f.bytes], f.name), path: f.name })),
      "skins",
    );
    const [script, builtIn] = (await report).left_out;
    expect(script?.name).toBe("x-script.ngfxe-skin");
    expect(script?.why).toMatch(/^invalid skin: .*with no script$/);
    expect(builtIn).toEqual({
      name: "demo-svg.ngfxe-skin",
      why: "`demo-svg` is a built-in skin's id: give yours another",
    });
  });
});
