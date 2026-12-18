// SPDX-License-Identifier: MPL-2.0
// The skins' cases for the tests that replay them, read together from `./generated/skin-cases/`: a file a product and
// `rules.json`, written by `cargo xtask gen ts` from the shell's skins and `ngfxe_skin`. What each holds is said where
// they are made (`ngfxe-app-shell/tests/skin_cases.rs`). A new product's file is one of them by being there. No page
// imports this: the cases are larger than the app's code.

import type { Face } from "./generated/protocol.ts";
import rules from "./generated/skin-cases/rules.json" with { type: "json" };
import type { Skin5Cap, Skin5Key } from "./generated/skin-5.ts";

/** A point of a view's picture, and what the skin crate's hit test finds there: a key (its index in the face), a move
 *  (the pose it leads to), or nothing. */
export interface SkinCasePoint {
  readonly at: readonly [number, number];
  readonly key?: number;
  readonly move?: number;
}

/** A registered board's face as the shell makes it, or the test phone's, with a case for each view of each of its
 *  picture looks. */
export interface SkinCaseFace {
  readonly name: string;
  readonly face: Face;
  readonly cases: readonly {
    /** The look, as a phone's options name it (`rh-20/grey`). */
    readonly skin: string;
    readonly view: string;
    readonly points: readonly SkinCasePoint[];
  }[];
}

type Pt = readonly [number, number];
/** A part of a view: its key, or its cap, by index. */
type Part = { readonly key: number } | { readonly cap: number };

/** A built-in picture view's mirror frame, with the keys and caps it is found from. */
export interface SkinCaseFrame {
  readonly look: string;
  readonly view: string;
  readonly keys: readonly Skin5Key[];
  readonly caps: readonly Skin5Cap[];
  readonly pairs: readonly { readonly parts: readonly [Part, Part]; readonly middles: readonly [Pt, Pt] }[];
  readonly centres: readonly { readonly part: Part; readonly middle: Pt }[];
  readonly frame: {
    readonly at: Pt;
    readonly dir: Pt;
    readonly keystone: number;
    readonly skew: number;
    readonly plane: boolean;
    readonly pairs: number;
    readonly centres: number;
    readonly misfit: number;
  } | null;
  readonly words?: string;
  readonly points?: readonly { readonly at: Pt; readonly mirror: Pt }[];
}

interface Product {
  readonly faces: readonly SkinCaseFace[];
  readonly frames: readonly SkinCaseFrame[];
}

const PRODUCTS = Object.values(
  import.meta.glob<Product>(["./generated/skin-cases/*.json", "!**/rules.json"], { eager: true, import: "default" }),
);

/** The faces, in the order of their files' names, the test phone that opens last. */
export const SKIN_FACES: readonly SkinCaseFace[] = PRODUCTS.flatMap((p) => p.faces);

/** The built-in picture views' frames. */
export const SKIN_FRAMES: readonly SkinCaseFrame[] = PRODUCTS.flatMap((p) => p.frames);

/** What is no product's: the keys the fit ties and its largest keystone (`frames`), the export rule's cases, the SVG
 *  sizes. */
export const SKIN_RULES = rules;
