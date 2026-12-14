// SPDX-License-Identifier: MPL-2.0
// A link in text, with the kit's focus ring and the hand cursor of every link with an address. Three tones: `prose` (a
// link among sentences) and `action` (a link-like control: "Clear all", "Show more"), both in the text colour and
// underlined; `quiet` (a name in a list or a table), underlined under the pointer. Its hit area reaches
// `--spacing-hit-text` above and below its line without changing the line's height. Its focus ring stands apart from
// its words, the ground between (`ring="apart"`); where brackets or other marks stand right beside them, as in
// "(pull request #110)", on its words' edge (`ring="edge"`, `--focus-offset`), so it never paints over them. A link
// that acts rather than goes is a button (`asChild` round one), with the arrow cursor of any control.

import { Slot } from "@radix-ui/react-slot";
import type { ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

type Tone = "prose" | "action" | "quiet";

/** Where its focus ring stands: apart from its words, or on their edge where marks stand right beside them. */
type Ring = "apart" | "edge";

const TONES: Record<Tone, string> = {
  prose:
    "text-foreground underline decoration-underline hover:decoration-foreground pressed:decoration-foreground demo-hover:decoration-foreground",
  action:
    "text-foreground underline decoration-underline hover:decoration-foreground pressed:decoration-foreground demo-hover:decoration-foreground",
  quiet:
    "hover:text-foreground hover:underline pressed:text-foreground pressed:underline demo-hover:text-foreground demo-hover:underline",
};

/** The link's classes, for a component that renders its own element (a router's link, a cell's anchor); `hit`, its
 *  band above and below its line (off for a link in a box of its own); `ring`, where its focus ring stands. */
function textLinkClass(tone: Tone = "prose", hit = true, ring: Ring = "apart"): string {
  return cn(
    interactive({ focus: ring === "edge" ? "outside" : "apart", hit: hit ? "text" : false, icon: "none", dim: false }),
    "rounded-sm underline-offset-4",
    TONES[tone],
  );
}

function TextLink({
  className,
  tone = "prose",
  hit = true,
  ring = "apart",
  asChild = false,
  ...props
}: ComponentProps<"a"> & { tone?: Tone; hit?: boolean; ring?: Ring; asChild?: boolean }) {
  const Comp = asChild ? Slot : "a";
  return <Comp data-slot="text-link" className={cn(textLinkClass(tone, hit, ring), className)} {...props} />;
}

export { TextLink, textLinkClass };
