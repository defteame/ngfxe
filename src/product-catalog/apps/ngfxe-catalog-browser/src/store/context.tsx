// SPDX-License-Identifier: MPL-2.0
// The catalog's store in React: one a page (a test makes its own), handed down by context, read by selectors.

import { type ReactNode, createContext, useContext } from "react";
import { useStore } from "zustand";

import type { Catalog, CatalogStore } from "./catalog.ts";

const CatalogContext = createContext<CatalogStore | null>(null);

export function CatalogProvider({ store, children }: { store: CatalogStore; children: ReactNode }): ReactNode {
  return <CatalogContext value={store}>{children}</CatalogContext>;
}

/** The page's store, for actions taken outside a render; null outside a provider. */
export function useCatalogStoreOrNull(): CatalogStore | null {
  return useContext(CatalogContext);
}

/** The page's store, for actions taken outside a render. */
export function useCatalogStore(): CatalogStore {
  const store = useContext(CatalogContext);
  if (store === null) throw new Error("no CatalogProvider above");
  return store;
}

/** A slice of the state; the component renders again when it changes (compared with `Object.is`). */
export function useCatalog<T>(selector: (s: Catalog) => T): T {
  return useStore(useCatalogStore(), selector);
}
