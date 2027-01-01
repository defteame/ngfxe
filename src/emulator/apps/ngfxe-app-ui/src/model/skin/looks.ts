// SPDX-License-Identifier: MPL-2.0
// The phone's looks as skins (`ngfxe.skin/5`, `docs/architecture/apps.md#phone-skins`): a face lists every skin that
// fits the phone (`Face.skins`); the options keep the look and its reference (`look`, `skin`: `package/id`); `skinFor`
// chooses (`@ngfxe/core`). Here: a look's value for the menus' radio groups and the select, its name there (*Phone
// photo*, *Phone drawing*, *Generic*), and a Generic skin's colours as the drawn phone's CSS variables. A key's
// highlight is the page's own, the same on every skin (`features/phone/face/Face.module.css`).

import { kindOf, lookOfKind, skinFor, skinRef, type Skin5Colours } from "@ngfxe/core";

import type { Face, Look, Skin, SkinView } from "../../core/types";
import { dashes } from "../../shared/lib/text";

export { skinFor };

/** A look and its skin as one value (`photo:rh-20/grey`), for a radio group or a select. */
export function lookValue(skin: Pick<Skin, "kind" | "package" | "id">): string {
  return `${lookOfKind(skin.kind)}:${skinRef(skin)}`;
}

/** The value of a look before a phone is identified (no face, no skin of its own): its kind alone. */
export function genericLookValue(look: Look): string {
  return lookValue({ kind: kindOf(look), package: "", id: "" });
}

/** A value `lookValue` made, read back: the look and the skin's reference. */
export function lookOf(value: string): { look: Look; skin: string } {
  const i = value.indexOf(":");
  const kind = i < 0 ? value : value.slice(0, i);
  return { look: kind === "drawn" ? "drawn" : "photo", skin: i < 0 ? "" : value.slice(i + 1) };
}

/** The value of what a face shows in `look` with the options' reference, or "" when the look has no skin. */
export function shownValue(face: Pick<Face, "skins">, look: Look, ref: string): string {
  const s = skinFor(face, look, ref);
  return s ? lookValue(s) : "";
}

/** A look's kind in the app's words (*Phone photo*, *Generic*: under the menus' *Look*). */
export const LOOK_NAMES: Record<Look, string> = { photo: "Phone photo", drawn: "Generic" };

/** A picture look whose pictures are drawings (SVG files), in the app's words. */
export const DRAWING_NAME = "Phone drawing";

type Named = Pick<Skin, "kind" | "package" | "id" | "installed" | "title"> & {
  /** Its views (a picture look's): the first's picture says whether it is a photo or a drawing. */
  views?: readonly Pick<SkinView, "format">[];
};

/** A look's kind's name: *Phone photo*, *Phone drawing* where its picture is an SVG drawing, *Generic*. */
function kindName(skin: Named): string {
  const look = lookOfKind(skin.kind);
  return look === "photo" && skin.views?.[0]?.format === "svg" ? DRAWING_NAME : LOOK_NAMES[look];
}

/**
 * A skin's name in a menu or a select: its kind's — *Phone photo* (*Phone drawing*), *Generic* —, not the picture's title. Where the
 * phone has more than one skin of the kind (`among`: its skins), only what tells this one apart follows: *installed*
 * for the one the person installed beside a built-in one, else the skin's own short title where it has one no other
 * has (with *installed* where a built-in one has the same), else its package's id, after the title where the package
 * has several; the only one of its kind is never suffixed, nor the built-in Generic phone, which has no
 * package.
 */
export function lookName(skin: Named, among: readonly Named[]): string {
  const name = kindName(skin);
  const kind = among.filter((s) => s.kind === skin.kind);
  if (kind.length <= 1 || skin.package === "") return name;
  const alike = kind.filter((s) => s.installed === skin.installed);
  if (alike.length > 1) {
    const own = skin.title !== "" && alike.filter((s) => s.title === skin.title).length === 1;
    const looks = alike.filter((s) => s.package === skin.package).length;
    const words = own ? skin.title : skin.title !== "" && looks > 1 ? `${skin.title}, ${skin.package}` : skin.package;
    // a copy of the built-in one has its looks' titles too
    const copy = skin.installed && kind.some((s) => !s.installed && s.title === words);
    return `${name} — ${words}${copy ? ", installed" : ""}`;
  }
  return skin.installed ? `${name} — installed` : name;
}

/** A skin package's title in the page's words (the em dash for the package's "--"). */
export function packageTitle(skin: Pick<Skin, "package_title">): string {
  return dashes(skin.package_title);
}

/** A picture's credit as the page shows it: its credit line, which carries its year where known ("Nokia press image,
 *  2003"); "" where the skin records none. */
export function photoCredit(view: Pick<SkinView, "credit">): string {
  return view.credit.trim();
}

/** What a view's picture is, in a word for its credit's line: a drawing (an SVG file), else a photo. */
export function pictureWord(view: Pick<SkinView, "format">): "Photo" | "Drawing" {
  return view.format === "svg" ? "Drawing" : "Photo";
}

/** What a skin is, in full, for a tooltip: its package's title (whose, of what year), and whether the person installed
 *  it. The name in the menu does not carry it (`lookName`). */
export function lookTitle(skin: Pick<Skin, "package_title" | "installed">): string {
  return skin.installed ? `${packageTitle(skin)} (installed)` : packageTitle(skin);
}

/** A generic look's colours by their names, in the format's order (`ngfxe_skin`'s `Colours`): the words their fields
 *  are labelled by; the drawn phone's CSS variable each sets (the flat phone takes one colour where the palette gives a
 *  pair, its body's top and its keys' light; the call keys' handsets their own colours alone); and the drawn phone's own
 *  where a look leaves it empty (the theme's `drawn-*` tokens; the call keys' those of the labels). */
export const LOOK_COLOURS: Readonly<
  Record<keyof Skin5Colours, { readonly words: string; readonly cssVar: string; readonly own: string }>
> = {
  body_top: { words: "Body", cssVar: "--drawn-body", own: "var(--drawn-body)" },
  body_edge: { words: "Body's edge", cssVar: "--drawn-line", own: "var(--drawn-line)" },
  bezel: { words: "Bezel", cssVar: "--drawn-glass", own: "var(--drawn-glass)" },
  key: { words: "Key", cssVar: "--drawn-key", own: "var(--drawn-key)" },
  key_down: { words: "Key held", cssVar: "--drawn-key-pressed", own: "var(--drawn-key-pressed)" },
  key_edge: { words: "Key's edge", cssVar: "--drawn-key-line", own: "var(--drawn-key-line)" },
  label: { words: "Label", cssVar: "--drawn-symbol", own: "var(--drawn-symbol)" },
  label_lit: { words: "Label lit", cssVar: "--drawn-symbol-lit", own: "var(--drawn-symbol-lit)" },
  sub: { words: "Sub keys", cssVar: "--drawn-symbol-faint", own: "var(--drawn-symbol-faint)" },
  send: { words: "Send key", cssVar: "--send", own: "var(--drawn-symbol)" },
  send_down: { words: "Send key held", cssVar: "--send-down", own: "var(--drawn-symbol-lit)" },
  end: { words: "End key", cssVar: "--end", own: "var(--drawn-symbol)" },
  end_down: { words: "End key held", cssVar: "--end-down", own: "var(--drawn-symbol-lit)" },
};

/** The colours' names, in the format's order. */
export const COLOUR_NAMES = Object.keys(LOOK_COLOURS) as readonly (keyof Skin5Colours)[];

/** Why `colour` is no colour the format writes (`#rrggbb`, either case), in words; null where it is one. */
export function colourRefusal(colour: string): string | null {
  return /^#[0-9a-f]{6}$/i.test(colour) ? null : "A colour as #rrggbb.";
}

const hex = (n: number) => n.toString(16).padStart(2, "0");

/** A drawn skin's colours as CSS variables (none for no skin). */
export function drawnVars(skin: Pick<Skin, "colours"> | null): Record<string, string> {
  const out: Record<string, string> = {};
  for (const c of skin?.colours ?? []) {
    if (Object.hasOwn(LOOK_COLOURS, c.name)) {
      out[LOOK_COLOURS[c.name as keyof Skin5Colours].cssVar] = `#${hex(c.rgb[0])}${hex(c.rgb[1])}${hex(c.rgb[2])}`;
    }
  }
  return out;
}
