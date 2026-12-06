// SPDX-License-Identifier: MPL-2.0
// A page with the side panel (`?open=`): a plain click on a product type's link opens it there with a new history
// entry, so Back closes it, and the focus goes to its heading; another link swaps it in place. Its × and Escape go back
// where this app opened it, else leave the address without it. Docked or a sheet as the shell says.

import { type ReactNode, useCallback } from "react";

import type { PanelState } from "../../model/routes.ts";
import type { ProductTab } from "../../model/tabs.ts";
import { useLookups } from "../../store/hooks.ts";
import { useShellLayout } from "../../shared/layout/ShellProvider.tsx";
import { useCloseOnEscape } from "../../shared/lib/escape.ts";
import { focusWhenDrawn } from "../../shared/lib/focus.ts";
import { goBack, navigate, panelPushed } from "../../shared/lib/router.ts";
import { type OpenPanel, PanelLinks } from "../parts/index.ts";
import { ProductPanel } from "./ProductPanel.tsx";

export function WithPanel({
  panel,
  hrefOf,
  children,
}: {
  panel: PanelState;
  /** The page's address with this panel. */
  hrefOf: (panel: PanelState) => string;
  children: ReactNode;
}): ReactNode {
  const lookups = useLookups();
  const place = useShellLayout().panel;
  const { open, tab } = panel;
  const shown = open !== null && lookups.productById.has(open) ? open : null;
  const show = useCallback<OpenPanel>(
    (id, opts = {}) => {
      if (open !== null) {
        navigate(hrefOf({ open: id, tab }), { replace: true, panel: panelPushed() });
        return;
      }
      navigate(hrefOf({ open: id, tab }), { panel: true });
      if (opts.keepFocus !== true) focusWhenDrawn("[data-panel-title]", { preventScroll: true });
    },
    [open, tab, hrefOf],
  );
  const close = () => (panelPushed() ? goBack() : navigate(hrefOf({ open: null, tab: "facts" }), { replace: true }));
  useCloseOnEscape(open === null ? null : close);
  const onTab = (t: ProductTab) => navigate(hrefOf({ open, tab: t }), { replace: true, panel: panelPushed() });
  return (
    <PanelLinks open={show}>
      <div className="flex min-h-0 min-w-0 flex-1">
        <div data-scroller="beside-panel" className="flex min-w-0 flex-1 flex-col overflow-y-auto overscroll-contain">
          {children}
        </div>
        {shown !== null ? <ProductPanel id={shown} tab={tab} place={place} onTab={onTab} onClose={close} /> : null}
      </div>
    </PanelLinks>
  );
}
