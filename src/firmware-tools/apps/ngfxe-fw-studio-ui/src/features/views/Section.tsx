// SPDX-License-Identifier: MPL-2.0
// A section of the details, its title a disclosure: the kit's plain collapsible.

import type { ReactNode } from "react";

import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";

export function Section({ title, open = true, children }: { title: string; open?: boolean; children: ReactNode }) {
  return (
    <Collapsible variant="plain" summary={title} open={open}>
      <div className="pt-1 pb-2">{children}</div>
    </Collapsible>
  );
}
