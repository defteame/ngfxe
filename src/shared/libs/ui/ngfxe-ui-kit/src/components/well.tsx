// SPDX-License-Identifier: MPL-2.0
// A well let into a panel (the running phone's menu): its own background, a step darker than the panel's, with tokens
// that keep words and lines readable on it (`../styles.css`'s `[data-surface="well"]`); controls on it stand on
// `--menu-control` (as their `--card`). A segmented track keeps its quiet fill.

import { Slot } from "@radix-ui/react-slot";
import type { ComponentProps } from "react";

function Well({ asChild = false, ...props }: ComponentProps<"div"> & { asChild?: boolean }) {
  const Comp = asChild ? Slot : "div";
  return <Comp data-slot="well" data-surface="well" {...props} />;
}

export { Well };
