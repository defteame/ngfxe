// SPDX-License-Identifier: MPL-2.0
// The app at an address over a test catalog, with no server: a fresh store set on the catalog's index, reading the
// rest through a fake API over the catalog's own reading.
import { type RenderResult, cleanup, render } from "@testing-library/react";

import { DESKTOP_LAYOUT, type LayoutPart, LayoutProvider } from "@ngfxe/ui-kit/layout";

import type { Catalog } from "../../test/support.ts";
import { App } from "../app/App.tsx";
import { type CatalogStore, createCatalog } from "../store/catalog.ts";
import { forgetStored } from "../store/prefs.ts";
import { type FakeApi, fakeApi } from "./fakeApi.ts";

export interface Rendered extends RenderResult {
  api: FakeApi;
  store: CatalogStore;
}

/** Renders the app at `path` over `catalog`'s reading, in a layout (a desktop's: 1440 wide, a mouse that hovers). */
export function renderAt(
  path: string,
  catalog: Catalog,
  layout: LayoutPart = DESKTOP_LAYOUT,
  api: FakeApi = fakeApi(catalog),
): Rendered {
  window.history.replaceState(null, "", path);
  const store = createCatalog(api, { index: catalog.current.index });
  const result = render(
    <LayoutProvider layout={layout}>
      <App catalog={store} />
    </LayoutProvider>,
  );
  return Object.assign(result, { api, store });
}

/** Unmounts the page, then forgets what the test kept in the browser: its storage and the values read from it. A
 *  mounted page would write its compare set back, and a test file's `afterEach` runs before the setup file's. */
export function forgetKept(): void {
  cleanup();
  window.localStorage.clear();
  forgetStored();
}

/** The address as a person reads it, decoded (a `+` in the query is a space). */
export const address = (): string =>
  window.location.pathname + decodeURIComponent(window.location.search.replaceAll("+", " "));
