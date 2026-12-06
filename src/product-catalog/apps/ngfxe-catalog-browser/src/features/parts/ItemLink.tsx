// SPDX-License-Identifier: MPL-2.0
// A link to an inventory item's page.

import { cn } from "@ngfxe/ui-kit/utils";

import { href } from "../../model/routes.ts";
import { useLookups } from "../../store/hooks.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { QUIET_LINK } from "../../shared/ui/links.ts";

/** An inventory item's name, linking to its page; an id not in the inventory is shown as is. */
export function ItemLink({ id, className }: { id: string; className?: string }) {
  const lookups = useLookups();
  const item = lookups.itemById.get(id);
  if (item === undefined) return <span className={cn("font-mono text-micro", className)}>{id}</span>;
  return (
    <Link to={href.item(id)} title={`${item.id} — ${item.what}`} className={cn(QUIET_LINK, className)}>
      {item.name}
    </Link>
  );
}
