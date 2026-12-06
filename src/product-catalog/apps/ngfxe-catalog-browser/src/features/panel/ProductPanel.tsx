// SPDX-License-Identifier: MPL-2.0
// A product type in the side panel, the same body as its page's: docked at the end of the page beside a splitter (its
// width kept in this browser), or a full-height sheet over it.

import { ExternalLinkIcon, XIcon } from "lucide-react";
import { type ReactNode, useRef } from "react";

import { Button, buttonVariants } from "@ngfxe/ui-kit/components/button";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@ngfxe/ui-kit/components/sheet";
import { Splitter } from "@ngfxe/ui-kit/components/splitter";

import { href } from "../../model/routes.ts";
import type { ProductTab } from "../../model/tabs.ts";
import { useLookups } from "../../store/hooks.ts";
import { PANEL_WIDTH, usePref } from "../../store/prefs.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { ProductBody } from "../product/index.ts";

/** The narrowest the docked panel is drawn, CSS pixels. */
const MIN_WIDTH = 380;
const MAX_WIDTH = 1200;

export function ProductPanel({
  id,
  tab,
  place,
  onTab,
  onClose,
}: {
  id: string;
  tab: ProductTab;
  place: "dock" | "sheet";
  onTab: (tab: ProductTab) => void;
  onClose: () => void;
}): ReactNode {
  const lookups = useLookups();
  const [width, setWidth] = usePref("panel.width");
  const title = useRef<HTMLHeadingElement>(null);
  const model = lookups.productById.get(id)?.model ?? id;
  const name = `Nokia ${model}`;
  const body = <ProductBody key={id} id={id} tab={tab} anchor={null} onTab={onTab} inPanel />;
  const openPage = (
    <Link
      page
      to={href.product(id, tab)}
      className={buttonVariants({ variant: "outline", size: "sm" })}
      data-testid="open-as-page"
    >
      <ExternalLinkIcon aria-hidden="true" /> Open page
    </Link>
  );
  const designator = <span className="font-mono">{id}</span>;
  const heading = (
    <h2 ref={title} tabIndex={-1} data-panel-title="" title={name} className="truncate outline-none">
      {name}
    </h2>
  );
  if (place === "sheet")
    return (
      <Sheet open onOpenChange={(open) => (open ? undefined : onClose())}>
        <SheetContent
          side="right"
          className="w-full max-w-xl"
          data-testid="panel"
          data-product={id}
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            title.current?.focus();
          }}
        >
          <SheetHeader>
            <SheetTitle asChild>{heading}</SheetTitle>
            <SheetDescription>{designator}</SheetDescription>
          </SheetHeader>
          <SheetBody data-scroller="panel">{body}</SheetBody>
          <SheetFooter>{openPage}</SheetFooter>
        </SheetContent>
      </Sheet>
    );
  return (
    <>
      <Splitter
        label="Resize the panel"
        value={Math.max(MIN_WIDTH, width)}
        min={MIN_WIDTH}
        max={MAX_WIDTH}
        pane="after"
        onChange={setWidth}
        onReset={() => setWidth(PANEL_WIDTH)}
      />
      <aside
        aria-label={`${name}: ${id}`}
        data-testid="panel"
        data-product={id}
        style={{ width: Math.max(MIN_WIDTH, width) }}
        className="flex min-h-0 max-w-[calc(100%-var(--chrome-panel))] shrink-0 flex-col bg-background"
      >
        <PanelHeader
          title={heading}
          actions={
            <>
              {openPage}
              <Button variant="ghost" size="icon-sm" aria-label="Close the panel" onClick={onClose}>
                <XIcon aria-hidden="true" />
              </Button>
            </>
          }
        />
        <div data-scroller="panel" className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-4">
          {body}
        </div>
      </aside>
    </>
  );
}
