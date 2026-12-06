// SPDX-License-Identifier: MPL-2.0
// The product types' list (`/products`).

import type { ReactNode } from "react";

import { type Route, href } from "../../model/routes.ts";
import { count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { useCompare } from "../../store/prefs.ts";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { ListPage } from "./ListPage.tsx";

export function ProductsPage({ route }: { route: Extract<Route, { page: "products" }> }): ReactNode {
  const compare = useCompare();
  const lookups = useLookups();
  return (
    <div data-page="products" className="flex min-h-0 min-w-0 flex-1 flex-col">
      <ListPage
        list="products"
        state={route.list}
        opens={route.opens}
        catalogue={lookups.productCatalogue}
        rows={lookups.products}
        rowHref={(row) => href.product(row.id)}
        linkFields={["designator", "model"]}
        rich
        compare={compare}
        noun={["product type", "product types"]}
        placeholder="Search or filter"
        head={<PageHead title="Products" note={count(lookups.products.length, "product type")} />}
      />
    </div>
  );
}
