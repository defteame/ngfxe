// SPDX-License-Identifier: MPL-2.0
// The apps' icons: small pixel art, drawn at the very size its tile has on this screen, so that it is enlarged in whole steps
// and never smoothed.

import { Thumbs, type ThumbSource } from "@ngfxe/preview";

/** A tile's side, CSS pixels: in a row (the thumbnails' own), and in an app that is opened. */
export const ROW_ICON = 44;
export const LARGE_ICON = 96;

/** The icons of tiles of `side`. */
export const iconsOf = (bytes: ThumbSource["bytes"], side: number): Thumbs =>
  new Thumbs({ bytes, side: Math.round(side * (window.devicePixelRatio || 1)), tiles: true });
