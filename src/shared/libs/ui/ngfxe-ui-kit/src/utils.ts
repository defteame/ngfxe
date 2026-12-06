// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's class helper (MIT): class names joined (`clsx`), Tailwind's conflicting utilities resolved to the last
// (`tailwind-merge`), so a component's `className` overrides its defaults. It knows the kit's own tokens (the
// contract's, `@ngfxe/ui-tokens`): `text-body` is a size, not a colour (so a colour after it keeps it), `h-control` a
// height like `h-8`, and `font-control` a weight like `font-medium` (so a face's class beside it, `font-sans`, keeps
// it).
//
// shadcn/ui's notice, as its licence asks:
//
// ```text
// Copyright (c) 2023 shadcn
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
// ```

import { SPACING_TOKENS, TEXT_TOKENS, WEIGHT_TOKENS } from "@ngfxe/ui-tokens/names";
import { clsx, type ClassValue } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

/** The kit's type tokens (`--text-*`), its sizes (`--spacing-*`) and its weight, grouped as Tailwind's own: the
 *  contract's names (generated from its schema). */
const merge = extendTailwindMerge({
  extend: {
    theme: {
      text: [...TEXT_TOKENS],
      spacing: [...SPACING_TOKENS],
      "font-weight": [...WEIGHT_TOKENS],
    },
  },
});

export function cn(...inputs: ClassValue[]): string {
  return merge(clsx(inputs));
}
