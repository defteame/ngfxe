// SPDX-License-Identifier: MPL-2.0
// A block of code or log lines: the code face at the note's size, lines wrapped (a long unbroken word broken at the
// edge), on a quiet well with a hairline; at most `height` tall, the rest scrolled inside it.

import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "../utils";

const codeBlockVariants = cva("rounded-lg border bg-tint p-3 font-mono text-note wrap-anywhere whitespace-pre-wrap", {
  variants: {
    /** As tall as its lines, or at most a few of them (128 px; 256 px), the rest scrolled inside. */
    height: { auto: "", short: "max-h-32 overflow-auto", tall: "max-h-64 overflow-auto" },
  },
  defaultVariants: { height: "auto" },
});

function CodeBlock({ className, height, ...props }: ComponentProps<"pre"> & VariantProps<typeof codeBlockVariants>) {
  return <pre data-slot="code-block" className={cn(codeBlockVariants({ height }), className)} {...props} />;
}

export { CodeBlock };
