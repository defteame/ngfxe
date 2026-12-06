// SPDX-License-Identifier: MPL-2.0
// The stage's dither as a developer sets it: its amount (a share of the default: 0 none, 1 the default, up to 2) and
// its kind, the default first. The setting itself (values, names, what is kept) for the store and the controls; the
// tiles are `./ditherTiles.ts`'s, loaded only for a setting that is not the default. The default makes nothing: the
// sheet lays the committed tile (`../../styles/dither.png`).

import { roundHundredths } from "../../shared/lib/round";

/** The kinds, the default first; each a static tile. */
export const DITHER_KINDS = ["blue", "white", "ordered", "coarse", "none"] as const;
export type DitherKind = (typeof DITHER_KINDS)[number];

/** A dither: its kind, and its amount as a share of the default. */
export interface Dither {
  kind: DitherKind;
  amount: number;
}

/** The default. */
export const DITHER_DEFAULT: Dither = { kind: "blue", amount: 1 };
/** *Exaggerate ×20*: the dither drawn this many times stronger, since one to five levels are too few to judge by eye.
 *  For looking only, never kept. */
export const DITHER_EXAGGERATION = 20;
export const DITHER_MAX = 2;
export const DITHER_STEP = 0.05;

/** Each kind's name and a line on what it is good for, from its banding measure
 *  (`test/shots.mjs --scenes dither-kinds`). */
export const DITHER_WORDS: Record<DitherKind, { name: string; line: string }> = {
  blue: {
    name: "Fine noise",
    line: "No bands, no grain.",
  },
  white: {
    name: "Plain noise",
    line: "No bands; faint mottle.",
  },
  ordered: {
    name: "Ordered pattern",
    line: "8 × 8 pattern; visible up close.",
  },
  coarse: {
    name: "Coarse grain",
    line: "Twice the size; visible grain.",
  },
  none: {
    name: "None",
    line: "Bands show.",
  },
};

/** Whether a dither is the default (nothing is made for it). */
export function isDefaultDither(d: Dither): boolean {
  return d.kind === DITHER_DEFAULT.kind && d.amount === DITHER_DEFAULT.amount;
}

/** An amount within the slider's range, on its steps. */
export function ditherAmount(v: number): number {
  if (!Number.isFinite(v)) return DITHER_DEFAULT.amount;
  const stepped = Math.round(Math.min(DITHER_MAX, Math.max(0, v)) / DITHER_STEP) * DITHER_STEP;
  return roundHundredths(stepped);
}

/** A kept dither (`ngfxe.dither.kind`, `ngfxe.dither.amount` in percent); anything else reads as the default. */
export function ditherOf(kind: string | null, amount: string | null): Dither {
  const k = (DITHER_KINDS as readonly (string | null)[]).includes(kind) ? (kind as DitherKind) : DITHER_DEFAULT.kind;
  const a = amount === null || amount.trim() === "" ? NaN : Number(amount) / 100;
  return { kind: k, amount: ditherAmount(a) };
}
