// SPDX-License-Identifier: MPL-2.0
// The hardware inventory (`/hardware`) in the page's tabs: the items (the list page over the inventory's fields), the
// kinds, and the families and nodes. A tab replaces the address, and the head stays drawn over every part, so the tabs
// keep the focus.

import type { ReactNode } from "react";

import { Tabs, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";
import { cn } from "@ngfxe/ui-kit/utils";

import { HARDWARE_PARTS, type HardwarePart, type Route, href } from "../../model/routes.ts";
import { count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { navigate } from "../../shared/lib/router.ts";
import { Count } from "../../shared/ui/Count.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { ListPage } from "../list/index.ts";
import { FamiliesTab } from "./FamiliesTab.tsx";
import { KindsTab } from "./KindsTab.tsx";

const TITLES: Record<HardwarePart, string> = { items: "Items", kinds: "Kinds", families: "Families and nodes" };

/** The inventory's parts as the page's tabs, each a link to its address. The part below is the page's whole body, not
 *  a tab panel, so the tabs carry no aria-controls. */
function Parts({ at }: { at: HardwarePart }): ReactNode {
  const { items, index } = useLookups();
  const n: Record<HardwarePart, number> = {
    items: items.length,
    kinds: index.inventory.kinds.length,
    families: index.inventory.families.length + index.inventory.nodes.length,
  };
  return (
    <Tabs
      value={at}
      onValueChange={(v) => {
        const next = HARDWARE_PARTS.find((key) => key === v);
        if (next !== undefined) navigate(href.hardware(next), { replace: true });
      }}
      className="shrink-0 gap-0"
    >
      <TabsList variant="page" stack="narrow" aria-label="The inventory's parts">
        {HARDWARE_PARTS.map((key) => (
          <TabsTrigger key={key} value={key} aria-controls={undefined} data-part={key} asChild>
            <Link to={href.hardware(key)} replace>
              {TITLES[key]}
              <Count n={n[key]} />
            </Link>
          </TabsTrigger>
        ))}
      </TabsList>
    </Tabs>
  );
}

export function Hardware({ route }: { route: Extract<Route, { page: "hardware" }> }): ReactNode {
  const lookups = useLookups();
  const { part } = route;
  return (
    <div data-page="hardware" className={cn("flex min-w-0 flex-1 flex-col", part === "items" && "min-h-0")}>
      <div className="flex shrink-0 flex-col gap-3 px-pad pt-4 pb-3">
        <PageHead title="Hardware" note={count(lookups.items.length, "inventory item")} />
        <Parts at={part} />
      </div>
      {part === "items" ? (
        <ListPage
          list="hardware"
          state={route.list}
          opens={route.opens}
          catalogue={lookups.hardwareCatalogue}
          rows={lookups.items}
          rowHref={(row) => href.item(row.id)}
          linkFields={["id", "name"]}
          rich={false}
          compare={null}
          noun={["inventory item", "inventory items"]}
          placeholder="Search or filter"
        />
      ) : (
        <div className="border-t">
          <div className="mx-auto flex w-full max-w-page-max flex-col gap-page-gap p-4 @3xl/page:p-6">
            {part === "kinds" ? <KindsTab /> : <FamiliesTab />}
          </div>
        </div>
      )}
    </div>
  );
}
