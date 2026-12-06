// SPDX-License-Identifier: MPL-2.0
// A link to a product type: its page, or the side panel where one is provided (`./openIn.ts`).

import { cn } from "@ngfxe/ui-kit/utils";

import { href } from "../../model/routes.ts";
import { useLookups } from "../../store/hooks.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { QUIET_LINK } from "../../shared/ui/links.ts";

/** A product type's model and designator, linking to it. */
export function ProductLink({ id, className }: { id: string; className?: string }) {
  const lookups = useLookups();
  const row = lookups.productById.get(id);
  return (
    <Link to={href.product(id)} className={cn(QUIET_LINK, className)}>
      {row === undefined || row.model === id ? "" : `${row.model} `}
      <span className="font-mono text-micro whitespace-nowrap text-muted-foreground">{id}</span>
    </Link>
  );
}
