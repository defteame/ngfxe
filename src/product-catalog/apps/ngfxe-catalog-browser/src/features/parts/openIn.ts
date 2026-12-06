// SPDX-License-Identifier: MPL-2.0
// Where the side panel is provided (`features/panel`), a plain click on a product type's page link opens it there.
// The panel provides it; the links read it.

import { type ReactNode, createContext, createElement, useCallback, useContext } from "react";

import { parseRoute } from "../../model/routes.ts";
import { LinkFollow } from "../../shared/ui/Link.tsx";

/** Opens a product type in the side panel: the focus goes to its heading unless `keepFocus` (a table browsed by the
 *  keyboard keeps it). */
export type OpenPanel = (id: string, opts?: { keepFocus?: boolean }) => void;

/** The side panel's opener; null where no panel is provided. */
export const OpenInPanel = createContext<OpenPanel | null>(null);

/** The side panel's opener, where one is provided. */
export function useOpenInPanel(): OpenPanel | null {
  return useContext(OpenInPanel);
}

/** `children` with their product type links opening the side panel through `open`. */
export function PanelLinks({ open, children }: { open: OpenPanel; children: ReactNode }): ReactNode {
  const follow = useCallback(
    (to: string) => {
      const url = new URL(to, "http://localhost");
      const route = parseRoute({ path: url.pathname, search: url.search, hash: url.hash });
      if (route.page !== "product" || url.search !== "" || url.hash !== "") return false;
      open(route.id);
      return true;
    },
    [open],
  );
  return createElement(
    OpenInPanel.Provider,
    { value: open },
    createElement(LinkFollow.Provider, { value: follow }, children),
  );
}
