// SPDX-License-Identifier: MPL-2.0
// A product type's page (`/products/<designator>`): its head (the crumbs, its name, the ones before and after it by
// designator) over its body, the same as the side panel's. The tab and the element marked are in the address.

import { ChevronLeftIcon, ChevronRightIcon } from "lucide-react";
import { type ReactNode, useMemo } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";

import { valueText } from "../../model/list.ts";
import { type Route, href } from "../../model/routes.ts";
import { natural } from "../../model/sort.ts";
import type { Row } from "../../model/wire.ts";
import { useLookups } from "../../store/hooks.ts";
import { navigate } from "../../shared/lib/router.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { Page } from "../../shared/ui/Page.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { CRUMB_LINK } from "../../shared/ui/links.ts";
import { ProductBody } from "./ProductBody.tsx";

/** Orders rows by designator, numbers by value: `RH-9` before `RH-20`. */
const byDesignator = (a: Row, b: Row) => natural(a.id, b.id);

export function ProductPage({ route }: { route: Extract<Route, { page: "product" }> }): ReactNode {
  const { id, tab, anchor } = route;
  const lookups = useLookups();
  const row = lookups.productById.get(id);
  const order = useMemo(() => [...lookups.products].sort(byDesignator), [lookups.products]);
  const at = row === undefined ? -1 : order.indexOf(row);
  const before = at < 0 ? undefined : order[at - 1];
  const after = at < 0 ? undefined : order[at + 1];
  const generation = row?.generation ?? null;
  const generationDef = lookups.productCatalogue.get("generation");
  const neighbour = (to: Row | undefined, which: "prev" | "next") =>
    to === undefined ? null : (
      <Link
        to={href.product(to.id)}
        className={buttonVariants({ variant: "ghost", size: "sm" })}
        aria-label={`${which === "prev" ? "Previous" : "Next"}: ${to.id}`}
        data-testid={which}
      >
        {which === "prev" ? <ChevronLeftIcon aria-hidden="true" /> : null}
        <span className="font-mono">{to.id}</span>
        {which === "next" ? <ChevronRightIcon aria-hidden="true" /> : null}
      </Link>
    );
  return (
    <Page name="product">
      <PageHead
        crumbs={[
          <Link key="list" to={href.products()} className={CRUMB_LINK}>
            Products
          </Link>,
          ...(generation === null
            ? []
            : [
                <Link key="gen" to={href.facet("products", "generation", generation)} className={CRUMB_LINK}>
                  {generationDef === undefined ? generation : valueText(generationDef, generation)}
                </Link>,
              ]),
        ]}
        title={row === undefined ? id : `Nokia ${row.model}`}
        actions={
          <>
            {neighbour(before, "prev")}
            {neighbour(after, "next")}
          </>
        }
      />
      <ProductBody
        id={id}
        tab={tab}
        anchor={anchor}
        onTab={(t, opts = {}) =>
          navigate(href.product(id, t, opts.anchor ?? null), opts.push === true ? {} : { replace: true })
        }
      />
    </Page>
  );
}
