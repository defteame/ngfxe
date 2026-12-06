// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's RadioGroup (MIT, new-york-v4) over Radix's: a `radiogroup` of `radio` buttons; the arrow keys move the
// choice. Under a finger each hit area is a 44 px square. Its edge is a field's (`--input`, 3:1 on any surface), the
// secondary words' colour under a pointer.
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

import * as RadioGroupPrimitive from "@radix-ui/react-radio-group";
import type { ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

function RadioGroup({ className, ...props }: ComponentProps<typeof RadioGroupPrimitive.Root>) {
  return <RadioGroupPrimitive.Root data-slot="radio-group" className={cn("grid gap-2", className)} {...props} />;
}

function RadioGroupItem({ className, ...props }: ComponentProps<typeof RadioGroupPrimitive.Item>) {
  return (
    <RadioGroupPrimitive.Item
      data-slot="radio-group-item"
      className={cn(
        // its ring on its edge while empty (over its grey line, one line); chosen, apart from its disc in the ring's hue
        // (as a primary button's fill), the ground between: on the disc it would only grow the mark
        interactive({ focus: "field", icon: "none", dim: false }),
        "data-[state=checked]:focus-visible:outline-offset-(--focus-offset-apart) data-[state=checked]:demo-focus:outline-offset-(--focus-offset-apart)",
        "relative aspect-square size-(--spacing-check) shrink-0 rounded-full border border-input bg-choice text-primary transition-[color,background-color,border-color,box-shadow] disabled:opacity-(--opacity-disabled) aria-invalid:border-destructive data-[state=checked]:border-primary data-[state=checked]:bg-primary not-disabled:data-[state=checked]:hover:bg-primary-hover not-disabled:data-[state=checked]:not-aria-invalid:hover:border-primary-hover not-disabled:data-[state=unchecked]:hover:overlay-hover not-disabled:data-[state=unchecked]:not-aria-invalid:hover:border-muted-foreground pointer-coarse:after:absolute pointer-coarse:after:-inset-[calc((var(--spacing-finger)-var(--spacing-check))/2+1px)] pointer-coarse:after:content-[''] not-disabled:data-[state=checked]:pressed:bg-primary-pressed not-disabled:data-[state=unchecked]:pressed:overlay-pressed",
        className,
      )}
      {...props}
    >
      <RadioGroupPrimitive.Indicator data-slot="radio-group-indicator" className="flex items-center justify-center">
        <span className="size-[calc(var(--spacing-check)*0.4)] rounded-full bg-primary-foreground" />
      </RadioGroupPrimitive.Indicator>
    </RadioGroupPrimitive.Item>
  );
}

export { RadioGroup, RadioGroupItem };
