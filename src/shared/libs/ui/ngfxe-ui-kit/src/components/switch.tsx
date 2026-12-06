// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Switch (MIT, new-york-v4) over Radix's: a `role="switch"` button named by its label, its size from the
// switch tokens. On, the primary with a thumb in the primary's words colour (readable on any hue); off, a white thumb
// on a field's edge (`--input`, 3:1). Its state is `aria-checked`; no word says on or off.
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

import * as SwitchPrimitive from "@radix-ui/react-switch";
import type { ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

function Switch({ className, ...props }: ComponentProps<typeof SwitchPrimitive.Root>) {
  return (
    <SwitchPrimitive.Root
      data-slot="switch"
      className={cn(
        // its ring on its edge while off (over the grey track's edge); on, apart from its track in the ring's hue (as a
        // primary button's fill), the ground between: on the track it would only grow the switch
        interactive({ focus: "outside", icon: "none", dim: false }),
        "data-[state=checked]:focus-visible:outline-offset-(--focus-offset-apart) data-[state=checked]:demo-focus:outline-offset-(--focus-offset-apart)",
        "peer relative inline-flex h-(--spacing-switch-h) w-(--spacing-switch-w) shrink-0 items-center rounded-full p-0.5 transition-colors duration-(--dur) after:absolute after:-inset-(--spacing-hit) after:content-[''] disabled:opacity-(--opacity-disabled) data-[state=checked]:bg-primary not-disabled:hover:data-[state=checked]:bg-primary-hover data-[state=unchecked]:bg-input not-disabled:hover:data-[state=unchecked]:bg-switch-hover pointer-coarse:after:-inset-y-[calc((var(--spacing-finger)-var(--spacing-switch-h))/2)] not-disabled:pressed:data-[state=checked]:bg-primary-pressed not-disabled:pressed:data-[state=unchecked]:bg-switch-pressed",
        className,
      )}
      {...props}
    >
      <SwitchPrimitive.Thumb
        data-slot="switch-thumb"
        className="pointer-events-none block size-(--spacing-thumb) rounded-full bg-knob shadow-thumb ring-0 transition-transform duration-(--dur) ease-(--ease-out) data-[state=checked]:translate-x-[calc(var(--spacing-switch-w)-var(--spacing-thumb)-0.25rem)] data-[state=checked]:bg-primary-foreground data-[state=unchecked]:translate-x-0"
      />
    </SwitchPrimitive.Root>
  );
}

export { Switch };
