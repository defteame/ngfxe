// SPDX-License-Identifier: MPL-2.0
// A package file as the demo core imports one: a `.ngfxe-skin` read as a stored zip (`./mockZip.ts`: the demo's own
// export, or one a scene writes), its `skin.json` at its root or in one top-level folder, read and checked
// (`./mockSkinCheck.ts`), and each picture it names an SVG drawing held to the format's static profile as far as the
// demo checks it (forbidden elements, event attributes), in the core's words (`docs/formats/skin.md`), so the demo
// refuses what the core refuses. The demo draws SVG pictures only: it refuses a package with a raster picture.

import type { Skin5Package } from "@ngfxe/core";

import { checkDemoSkin } from "./mockSkinCheck";
import { readStoredZip } from "./mockZip";

/** A package read from its file: its manifest, as read and as its text, and its drawings' text by their files. */
export interface PackageFile {
  pkg: Skin5Package;
  manifest: string;
  drawings: Record<string, string>;
}

/** The elements a picture may not hold, as far as the demo looks: script, foreign content, links, animation, lettering
 *  and filters. */
const REFUSED =
  /^(script|foreignObject|a|animate|animateMotion|animateTransform|set|discard|mpath|text|tspan|textPath|filter|fe[A-Z]\w*)$/;

/** Why an element a picture may not hold is refused (the core's words). */
function refusedElement(name: string): string {
  if (name === "script") return ": an SVG picture is a static drawing, with no script";
  if (name === "foreignObject") return ": an SVG picture holds SVG alone";
  if (name === "a") return ": an SVG picture links nowhere";
  if (["text", "tspan", "textPath"].includes(name)) {
    return ": a drawing's lettering is saved as paths, since fonts differ from one computer to another";
  }
  if (name === "filter" || name.startsWith("fe")) return ": an SVG picture takes no filter";
  return ": an SVG picture is a still drawing";
}

/** "a" or "an" before an element's name. */
function article(name: string): string {
  return /^[aeiou]/i.test(name) ? "an" : "a";
}

/** Where an SVG drawing leaves the static profile, as far as the demo checks it, in the core's words; null where it
 *  does not. */
export function profileFault(svg: string): string | null {
  for (const m of svg.matchAll(/<([A-Za-z][\w:.-]*)([^>]*)>/g)) {
    const name = m[1] ?? "";
    const line = svg.slice(0, m.index).split("\n").length;
    if (REFUSED.test(name)) {
      return `holds ${article(name)} \`${name}\` element (line ${String(line)})${refusedElement(name)}`;
    }
    const event = /\s(on[A-Za-z]+)\s*=/.exec(m[2] ?? "");
    if (event) {
      const attribute = event[1] ?? "";
      return (
        `gives its \`${name}\` (line ${String(line)}) the event attribute \`${attribute}\`: ` +
        "an SVG picture is a static drawing, with no script"
      );
    }
  }
  return null;
}

/** The package a `.ngfxe-skin` file's bytes hold, or why they hold none, in words. */
export function readPackageFile(bytes: Uint8Array): PackageFile | string {
  const files = readStoredZip(bytes);
  if (files === null) return "not a skin: no zip the demo reads (a stored one)";
  const at = files.find((f) => /^([^/]+\/)?skin\.json$/.test(f.name));
  if (at === undefined) return "not a skin: no skin.json at its root or in one top-level folder";
  const prefix = at.name.slice(0, at.name.length - "skin.json".length);
  const dec = new TextDecoder();
  const manifest = dec.decode(at.bytes);
  const errors = checkDemoSkin(manifest).findings.filter((f) => f.error);
  if (errors.length > 0) return `invalid skin: ${errors.map((f) => f.words).join("; ")}`;
  const pkg = JSON.parse(manifest) as Skin5Package;
  const named = new Set(pkg.looks.flatMap((l) => (l.kind === "picture" ? l.views.map((v) => v.picture.file) : [])));
  const drawings: Record<string, string> = {};
  for (const file of named) {
    const member = files.find((f) => f.name === `${prefix}${file}`);
    if (member === undefined) return `invalid skin: the picture ${file} is not in the package`;
    if (!/\.svg$/i.test(file)) return `the demo core draws SVG pictures alone: the picture ${file} is not one`;
    const svg = dec.decode(member.bytes);
    const fault = profileFault(svg);
    if (fault !== null) return `invalid skin: the picture ${file} ${fault}`;
    drawings[file] = svg;
  }
  return { pkg, manifest, drawings };
}
