// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Card (MIT, new-york-v4): a surface with a 1 px border, padded as a whole with `padding="page"` (a page's
// card of one block).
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

import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "../utils";

const cardVariants = cva("flex flex-col rounded-lg border bg-card text-card-foreground", {
  variants: { padding: { none: "", page: "p-6" } },
  defaultVariants: { padding: "none" },
});

/** A clickable card (a choice row, a tile, a radio card, a page's card that opens something): the hairline on the
 *  card's fill; under the pointer the quiet tint's step over its fill (`overlay-hover`, the same on any card, a chosen
 *  one's too) and its edge one step up, no more than the fill's (`--card-edge-hover`: a calm hover), more tint while
 *  held. A card in a state keeps its state's line under the pointer. Its focus ring and its chosen look are its own. */
const cardButton =
  "rounded-lg border bg-card transition-colors duration-(--dur-fast) not-disabled:hover:overlay-card-hover not-disabled:hover:border-card-edge-hover pressed:overlay-card-pressed demo-hover:overlay-card-hover demo-hover:border-card-edge-hover";

function Card({ className, padding, ...props }: ComponentProps<"div"> & VariantProps<typeof cardVariants>) {
  return <div data-slot="card" className={cn(cardVariants({ padding }), className)} {...props} />;
}

export { Card, cardButton };
