// SPDX-License-Identifier: MPL-2.0
// The page a route names, from its feature, once the first reading is in.

import type { ReactNode } from "react";

import { href, type Route } from "../model/routes.ts";
import { useCatalog } from "../store/context.tsx";
import { NotFound } from "../shared/ui/NotFound.tsx";
import { Page } from "../shared/ui/Page.tsx";
import { PageHead } from "../shared/ui/PageHead.tsx";
import { ComparePage } from "../features/compare/index.ts";
import { Family } from "../features/family/index.ts";
import { Hardware, ItemPage } from "../features/hardware/index.ts";
import { ProductsPage } from "../features/list/index.ts";
import { Overview } from "../features/overview/index.ts";
import { Problems } from "../features/problems/index.ts";
import { ProductPage } from "../features/product/index.ts";
import { Sources } from "../features/sources/index.ts";
import { Starting } from "./Starting.tsx";

export function RouteView({ route }: { route: Route }): ReactNode {
  const ready = useCatalog((s) => s.reading !== null);
  if (!ready) return <Starting />;
  switch (route.page) {
    case "overview":
      return <Overview />;
    case "products":
      return <ProductsPage route={route} />;
    case "product":
      return <ProductPage key={route.id} route={route} />;
    case "family":
      return <Family key={route.id} route={route} />;
    case "hardware":
      return <Hardware route={route} />;
    case "item":
      return <ItemPage key={route.id} route={route} />;
    case "compare":
      return <ComparePage route={route} />;
    case "problems":
      return <Problems />;
    case "sources":
      return <Sources route={route} />;
    case "missing":
      return (
        <Page name="missing">
          <PageHead title="Not found" />
          <NotFound
            title="No page is at this address"
            why="The link may be old, or mistyped."
            to={href.overview()}
            way="To the overview"
          />
        </Page>
      );
  }
}
