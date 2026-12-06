// SPDX-License-Identifier: MPL-2.0
// What the app says of each route: its title (the tab's, the one announced) and the page it is, apart from the panel
// open over it. `RouteView.tsx` draws each route's page from its feature.

import type { Lookups } from "../model/lookups.ts";
import type { Route } from "../model/routes.ts";

/** The words after a page's title in the tab's. */
export const APP_TITLE = "Product catalog";

/** A route's title. */
export function titleOf(route: Route, lookups: Lookups | null): string {
  const model = (id: string) => {
    const row = lookups?.productById.get(id);
    return row === undefined ? id : `Nokia ${row.model}`;
  };
  switch (route.page) {
    case "overview":
      return "Overview";
    case "products":
      return "Products";
    case "product":
      return model(route.id);
    case "family":
      return `${model(route.id)}: family`;
    case "hardware":
      return "Hardware";
    case "item":
      return lookups?.itemById.get(route.id)?.name ?? route.id;
    case "compare":
      return "Compare";
    case "problems":
      return "Problems";
    case "sources":
      return "Sources";
    case "missing":
      return "No page here";
  }
}

/** Which page a route shows: a change of it is a move to another page; the side panel, a list's state and a page's
 *  tabs are not. */
export function pageKey(route: Route): string {
  switch (route.page) {
    case "product":
    case "family":
    case "item":
      return `${route.page}/${route.id}`;
    default:
      return route.page;
  }
}
