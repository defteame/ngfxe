// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Checkbox (MIT, new-york-v4) over Radix's: a `role="checkbox"` button named by its label, for a form's
// field applied later (a Switch is for what applies at once). Under a finger its hit area is a 44 px square. Its edge
// is a field's (`--input`, 3:1 on any surface), the secondary words' colour under a pointer.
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

import * as CheckboxPrimitive from "@radix-ui/react-checkbox";
import { CheckIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

function Checkbox({ className, ...props }: ComponentProps<typeof CheckboxPrimitive.Root>) {
  return (
    <CheckboxPrimitive.Root
      data-slot="checkbox"
      className={cn(
        // its ring on its edge while empty (over its grey line, one line); checked, apart from its fill in the ring's hue
        // (as a primary button's), the ground between: on the fill it would only grow the mark
        interactive({ focus: "field", icon: "none", dim: false }),
        "not-data-[state=unchecked]:focus-visible:outline-offset-(--focus-offset-apart) not-data-[state=unchecked]:demo-focus:outline-offset-(--focus-offset-apart)",
        "peer relative size-(--spacing-check) shrink-0 rounded-sm border border-input bg-choice transition-[background-color,border-color,box-shadow] not-disabled:not-data-[state=unchecked]:hover:bg-primary-hover not-disabled:not-data-[state=unchecked]:not-aria-invalid:hover:border-primary-hover disabled:opacity-(--opacity-disabled) aria-invalid:border-destructive data-[state=checked]:border-primary data-[state=checked]:bg-primary data-[state=checked]:text-primary-foreground not-disabled:data-[state=unchecked]:hover:overlay-hover not-disabled:data-[state=unchecked]:not-aria-invalid:hover:border-muted-foreground pointer-coarse:after:absolute pointer-coarse:after:-inset-[calc((var(--spacing-finger)-var(--spacing-check))/2+1px)] pointer-coarse:after:content-[''] not-disabled:not-data-[state=unchecked]:pressed:bg-primary-pressed not-disabled:data-[state=unchecked]:pressed:overlay-pressed",
        className,
      )}
      {...props}
    >
      <CheckboxPrimitive.Indicator
        data-slot="checkbox-indicator"
        className="flex items-center justify-center text-current transition-none"
      >
        <CheckIcon className="size-[calc(var(--spacing-check)-0.25rem)]" strokeWidth={3} />
      </CheckboxPrimitive.Indicator>
    </CheckboxPrimitive.Root>
  );
}

export { Checkbox };
