// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's NativeSelect (MIT, new-york-v4): a styled `<select>`, with the browser's own options, groups, keyboard
// and phone picker. Its width: its longest option's, a two-column form's choice width (`width="field"`, the whole
// column when the form stacks), or the column's (`"full"`). Its ring is the keyboard's alone: picked with a pointer it
// shows none (the browser draws a select's ring on a click too), unlike a text field, there to be typed in.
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

import { ChevronDownIcon } from "lucide-react";
import type { ComponentProps } from "react";

// what last moved the page, on its root (`data-input`): a select the pointer focused shows no ring
import "../open-focus";
import { cn } from "../utils";
import { interactive } from "./interactive";

const WIDTH = {
  fit: "w-fit",
  field: "w-full @lg:max-w-(--spacing-field)",
  full: "w-full",
} as const;

function NativeSelect({
  className,
  size = "default",
  width = "fit",
  wrapperClassName,
  ...props
}: Omit<ComponentProps<"select">, "size" | "width"> & {
  size?: "sm" | "default";
  width?: keyof typeof WIDTH;
  wrapperClassName?: string;
}) {
  return (
    <div
      className={cn("group/native-select relative min-w-0", WIDTH[width], wrapperClassName)}
      data-slot="native-select-wrapper"
      data-width={width}
    >
      <select
        data-slot="native-select"
        data-size={size}
        className={cn(
          interactive({ focus: "field", icon: "none", dim: false }),
          "in-data-[input=pointer]:focus-visible:outline-none",
          "h-input w-full min-w-0 appearance-none rounded-md border border-input bg-transparent pr-9 pl-3 text-field transition-[color,border-color] duration-(--dur-fast) not-disabled:hover:overlay-hover not-disabled:not-aria-invalid:hover:border-input-hover disabled:opacity-(--opacity-disabled) aria-invalid:border-destructive data-[size=sm]:h-control-sm",
          "aria-invalid:border-destructive",
          className,
        )}
        {...props}
      />
      <ChevronDownIcon
        className="pointer-events-none absolute top-1/2 right-3 size-icon-xs -translate-y-1/2 text-muted-foreground select-none"
        aria-hidden="true"
        data-slot="native-select-icon"
      />
    </div>
  );
}

function NativeSelectOption({ className, ...props }: ComponentProps<"option">) {
  return (
    <option
      data-slot="native-select-option"
      className={cn("bg-popover text-popover-foreground", className)}
      {...props}
    />
  );
}

function NativeSelectOptGroup({ className, ...props }: ComponentProps<"optgroup">) {
  return (
    <optgroup
      data-slot="native-select-optgroup"
      className={cn("bg-popover text-popover-foreground", className)}
      {...props}
    />
  );
}

export { NativeSelect, NativeSelectOptGroup, NativeSelectOption };
