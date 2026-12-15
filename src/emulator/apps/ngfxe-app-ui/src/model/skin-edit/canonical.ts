// SPDX-License-Identifier: MPL-2.0
// A manifest's canonical text (`docs/formats/skin.md`, Reading and writing), as `ngfxe-skin` writes it:
// two spaces an indent; an object's fields a line each, in the format's order (the crate's writer's: an item's name,
// then its short fields, then its outline and hole), whatever order the editor wrote them in, a field the format does
// not name after them as it stands; an outline's points and a shade's pairs one a line, each on one line; a list of
// numbers or words on its field's line; a list of anything else an item a line; an empty object `{}`; a newline at the
// end. Defaults are the document's to leave out (the editor writes none: `rotate` 0, `glow` 8, `pinned` false…), and a
// field with no value is not written. What the editor offers as the document's text (the browser's scenes compare it
// byte for byte with what Save would write).

import { COLOUR_NAMES } from "../skin/looks";

/** What an object is, by where it stands: its fields' order. */
type Kind =
  | "package"
  | "look"
  | "view"
  | "picture"
  | "credited"
  | "source"
  | "original"
  | "cutout"
  | "shade"
  | "screen"
  | "key"
  | "cap"
  | "light"
  | "move"
  | "colours"
  | "point";

/** Each object's fields in the format's order (the crate's `v5::write`). */
const ORDER: Readonly<Record<Kind, readonly string[]>> = {
  package: ["schema", "id", "title", "version", "author", "description", "fits", "looks"],
  look: ["kind", "id", "title", "swatch", "wears", "views", "colours", "model"],
  view: ["side", "pose", "picture", "frame", "scale", "screens", "keys", "caps", "lights", "moves"],
  picture: ["file", "credit", "terms", "licence", "sources", "original", "cutout"],
  credited: ["file", "credit", "terms", "licence", "sources"],
  source: ["url", "archive"],
  original: ["file", "sha256", "size"],
  cutout: ["reduce", "ground", "tolerance", "band", "holes", "shade"],
  shade: ["top", "right", "bottom", "left"],
  screen: ["display", "rect", "rotate"],
  key: ["key", "pinned", "outline"],
  cap: ["keys", "pinned", "outline", "hole"],
  light: ["light", "glow", "lit", "outline"],
  move: ["to", "outline"],
  colours: COLOUR_NAMES,
  point: ["at", "in", "out", "smooth"],
};

/** What a field of an object of kind `of` holds, where it is an object or a list of objects. */
function inside(of: Kind | undefined, field: string): Kind | undefined {
  switch (of) {
    case "package":
      return field === "looks" ? "look" : undefined;
    case "look":
      return field === "views" ? "view" : field === "colours" ? "colours" : field === "model" ? "credited" : undefined;
    case "view": {
      const items: Readonly<Record<string, Kind>> = {
        picture: "picture",
        screens: "screen",
        keys: "key",
        caps: "cap",
        lights: "light",
        moves: "move",
      };
      return items[field];
    }
    case "picture":
      return field === "sources"
        ? "source"
        : field === "original"
          ? "original"
          : field === "cutout"
            ? "cutout"
            : undefined;
    case "credited":
      return field === "sources" ? "source" : undefined;
    case "cutout":
      return field === "shade" ? "shade" : undefined;
    case "light":
      return field === "lit" ? "credited" : undefined;
    default:
      return undefined;
  }
}

/** An object's fields of a value, in the order of `kind`'s fields (the rest after them, as they stand). */
function fieldsOf(v: object, kind: Kind | undefined): [string, unknown][] {
  const fields = Object.entries(v).filter(([, x]) => x !== undefined);
  if (kind === undefined) return fields;
  const order = ORDER[kind];
  const rank = (k: string) => {
    const i = order.indexOf(k);
    return i < 0 ? order.length : i;
  };
  return fields
    .map((f, i) => ({ f, i }))
    .sort((a, b) => rank(a.f[0]) - rank(b.f[0]) || a.i - b.i)
    .map(({ f }) => f);
}

/** Whether `v` is a point of an outline as the format spells it: `[x, y]`, `[x, y, r]` or `{"at": …}`. */
function isPoint(v: unknown): boolean {
  if (Array.isArray(v)) return v.length >= 2 && v.length <= 3 && v.every((n) => typeof n === "number");
  return typeof v === "object" && v !== null && "at" in v;
}

/** Whether `v` is an outline: a list of points, one a line. */
function isRing(v: readonly unknown[]): boolean {
  return v.length > 0 && v.every(isPoint);
}

/** Whether `v` is a number, a word, a truth or nothing. */
function isPlain(v: unknown): boolean {
  return v === null || typeof v !== "object";
}

/** A value on one line: a list `[a, b]`, an object `{"k": v, …}` (a point's fields in their order). */
function inline(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(inline).join(", ")}]`;
  if (typeof v === "object" && v !== null) {
    const fields = fieldsOf(v, "at" in v ? "point" : undefined);
    return `{${fields.map(([k, x]) => `${JSON.stringify(k)}: ${inline(x)}`).join(", ")}}`;
  }
  return JSON.stringify(v);
}

/** A value written at the indent `at` (its first line where its field puts it), an object being of kind `kind`. */
function block(v: unknown, at: string, kind: Kind | undefined): string {
  const inner = `${at}  `;
  if (Array.isArray(v)) {
    if (v.length === 0 || v.every(isPlain)) return inline(v);
    const lines = isRing(v) ? v.map((p) => inner + inline(p)) : v.map((x) => inner + block(x, inner, kind));
    return `[\n${lines.join(",\n")}\n${at}]`;
  }
  if (typeof v === "object" && v !== null) {
    const fields = fieldsOf(v, kind);
    if (fields.length === 0) return "{}";
    const lines = fields.map(([k, x]) => `${inner}${JSON.stringify(k)}: ${block(x, inner, inside(kind, k))}`);
    return `{\n${lines.join(",\n")}\n${at}}`;
  }
  return JSON.stringify(v);
}

/** The canonical text of a manifest. */
export function canonicalText(manifest: unknown): string {
  return `${block(manifest, "", "package")}\n`;
}
