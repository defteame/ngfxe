// SPDX-License-Identifier: MPL-2.0
// A look's kind as the editor draws and says it: its icon (a picture, a palette, a box) and its words.

import { BoxIcon, ImageIcon, PaletteIcon, type LucideIcon } from "lucide-react";

import type { LookKind } from "../../model/skin-edit/structure";

export const KIND_ICON: Readonly<Record<LookKind, LucideIcon>> = {
  picture: ImageIcon,
  generic: PaletteIcon,
  model: BoxIcon,
};

export const KIND_WORDS: Readonly<Record<LookKind, string>> = {
  picture: "a picture look",
  generic: "a generic look",
  model: "a 3D model look",
};
