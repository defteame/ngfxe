// SPDX-License-Identifier: MPL-2.0
// The demo core's import and export of a view's outlines as an SVG drawing (`Core.skinImportSvg`, `skinExportSvg`): the
// core's own reader is the format's one (`docs/formats/skin.md#outlines-from-svg`); the demo stands
// in for it on the keys alone. A drawing's `<rect>` named `key-<name>` (by its `id`) replaces that key's outline on the
// view with the rectangle's four corners, or adds the key where the view has none; a shape of another name, or of
// another element, is left alone as of no known kind; each key of the view the drawing does not name is left alone. Its
// export draws each key of the view as a polygon of its points named so (no curve: the demo draws none), sized to the
// picture.

import {
  viewKey,
  type Skin5Package,
  type Skin5Point,
  type Skin5View,
  type SkinSvgExported,
  type SkinSvgImported,
  type SkinSvgRow,
} from "@ngfxe/core";

import { notJson } from "../shared/lib/text";

/** The view a `<look>/<side>[@<pose>]` names in a manifest, or why there is none. */
function viewOf(m: Skin5Package, at: string): Skin5View | string {
  const [look, name] = at.split("/");
  const l = m.looks.find((x) => x.id === look);
  if (l?.kind !== "picture") return `the package has no picture look \`${String(look)}\``;
  return l.views.find((v) => viewKey(v) === name) ?? `the look \`${String(look)}\` has no view \`${String(name)}\``;
}

/** The manifest's text read, or why not. */
function manifestOf(text: string): Skin5Package | string {
  try {
    return JSON.parse(text) as Skin5Package;
  } catch (e) {
    return notJson("skin.json", e);
  }
}

/** The line of `text` the element whose `id` is `id` starts on (1 the first), as the demo finds it. */
function lineOf(text: string, id: string): number {
  const at = text.indexOf(`id="${id}"`);
  return at < 0 ? 0 : text.slice(0, at).split("\n").length;
}

export function importDemoSvg(manifest: string, view: string, svg: string): Promise<SkinSvgImported> {
  const m = manifestOf(manifest);
  if (typeof m === "string") return Promise.reject(new Error(m));
  const v = viewOf(m, view);
  if (typeof v === "string") return Promise.reject(new Error(v));
  const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
  if (doc.documentElement.nodeName !== "svg") return Promise.reject(new Error("the drawing is not SVG"));
  const rows: SkinSvgRow[] = [];
  const unknown: SkinSvgImported["unknown"][number][] = [];
  const named = new Set<string>();
  for (const el of doc.documentElement.querySelectorAll("[id]")) {
    const id = el.getAttribute("id") ?? "";
    const key = /^key-(.+)$/.exec(id)?.[1];
    const line = lineOf(svg, id);
    if (key === undefined || el.nodeName !== "rect") {
      unknown.push({ name: id, element: el.nodeName, line });
      continue;
    }
    const [x, y, w, h] = ["x", "y", "width", "height"].map((a) => Number(el.getAttribute(a) ?? "0")) as [
      number,
      number,
      number,
      number,
    ];
    const ring: [number, number][] = [
      [x, y],
      [x + w, y],
      [x + w, y + h],
      [x, y + h],
    ];
    named.add(key);
    const keys = (v.keys ??= []);
    const had = keys.find((k) => k.key === key);
    if (had !== undefined) had.outline = ring;
    else keys.push({ key, outline: ring });
    rows.push({
      name: id,
      item: `key ${key}`,
      outcome: had === undefined ? "added" : "replaced",
      reason: `from the rect on line ${String(line)}`,
      line,
      outline: JSON.stringify(ring),
      rect: null,
    });
  }
  for (const k of v.keys ?? []) {
    if (named.has(k.key)) continue;
    rows.push({ name: `key-${k.key}`, item: `key ${k.key}`, outcome: "left_alone", reason: "not in the drawing" });
  }
  const count = (o: SkinSvgRow["outcome"]) => rows.filter((r) => r.outcome === o).length;
  const lines = [
    `${String(count("replaced"))} replaced, ${String(count("added"))} added, ${String(count("refused"))} refused, ` +
      `${String(count("left_alone"))} left alone`,
  ];
  return Promise.resolve({ manifest: JSON.stringify(m, null, 2), rows, unknown, lines });
}

export function exportDemoSvg(manifest: string, view: string, size: [number, number]): Promise<SkinSvgExported> {
  const m = manifestOf(manifest);
  if (typeof m === "string") return Promise.reject(new Error(m));
  const v = viewOf(m, view);
  if (typeof v === "string") return Promise.reject(new Error(v));
  const [w, h] = size;
  const at = (p: Skin5Point): string => {
    const [x, y] = Array.isArray(p) ? p : p.at;
    return `${String(x)},${String(y)}`;
  };
  const paths = (v.keys ?? []).map((k) => `  <polygon id="key-${k.key}" points="${k.outline.map(at).join(" ")}"/>`);
  const svg = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${String(w)}" height="${String(h)}" viewBox="0 0 ${String(w)} ${String(h)}">`,
    ...paths,
    "</svg>",
    "",
  ].join("\n");
  return Promise.resolve({ svg, notes: [] });
}
