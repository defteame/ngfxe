// SPDX-License-Identifier: MPL-2.0
// A product type, on its page and in the side panel: its head (pictures, the one-line description, dates,
// specification), its account and notable facts, then the engineering record in tabs. A variant shows its model's
// sections and pictures (`same_as`) with its own cells over them.
//
// Built from the type's two files as they are (`GET /api/products/<designator>`), and its model's where it inherits.

import { type ReactNode, useLayoutEffect, useMemo, useState } from "react";

import { type Picture, inheritsFrom, known, phoneOf } from "../../model/account.ts";
import { productKey } from "../../model/keys.ts";
import { href } from "../../model/routes.ts";
import type { ProductTab } from "../../model/tabs.ts";
import type { ProductDetail } from "../../model/wire.ts";
import { useLookups, useResource, useResources } from "../../store/hooks.ts";
import { NotFound } from "../../shared/ui/NotFound.tsx";
import { Failed } from "../../shared/ui/Failed.tsx";
import { Account } from "./Account.tsx";
import { type Cite, anchorOf } from "./Markers.tsx";
import { Notable } from "./Notable.tsx";
import { ProductHead } from "./ProductHead.tsx";
import { ProductTabs } from "./ProductTabs.tsx";
import { pictureKey } from "./photos/PictureImage.tsx";
import { PictureViewer } from "./photos/PictureViewer.tsx";

export function ProductBody({
  id,
  tab,
  anchor,
  onTab,
  inPanel = false,
}: {
  id: string;
  tab: ProductTab;
  /** The element the address names (a source's entry, a cell), marked and scrolled to. */
  anchor: string | null;
  /** Shows a tab; `push` for one a marker leads to, with its `anchor`. */
  onTab: (tab: ProductTab, opts?: { push?: boolean; anchor?: string }) => void;
  /** In the side panel: its scroller is the panel's. */
  inPanel?: boolean;
}): ReactNode {
  const lookups = useLookups();
  const row = lookups.productById.get(id);
  const fetched = useResource(row === undefined ? null : productKey(id));
  const detail = fetched.value;
  // the types its sections and pictures inherit from (`same_as`), read alongside
  const inherits = detail === null ? [] : inheritsFrom(detail.facts);
  const targets = useResources(inherits.map(productKey));
  // what a marker leads to (a Sources entry, a Facts cell), marked and scrolled to; at first, the address's
  const [focus, setFocus] = useState<string | null>(anchor);
  const [viewing, setViewing] = useState<number | null>(null);

  const phone = useMemo(() => {
    if (detail?.id !== id) return null;
    const of = new Map<string, ProductDetail | null>();
    for (const t of inheritsFrom(detail.facts)) of.set(t, targets.get(productKey(t))?.value ?? null);
    const made = phoneOf(detail, of);
    // one that failed is said apart, not as still being read
    return { ...made, missing: made.missing.filter((t) => targets.get(productKey(t))?.status !== "error") };
  }, [detail, id, targets]);

  // once its tab shows a marker's target, scroll it to the middle and focus it
  useLayoutEffect(() => {
    if (focus === null || phone === null) return;
    const el = document.getElementById(focus);
    if (el === null) return;
    el.scrollIntoView({ block: "center" });
    el.focus({ preventScroll: true });
  }, [focus, tab, phone]);

  if (row === undefined) {
    return <NotFound title={`No product type is called ${id}`} to={href.products({ q: id })} way="Search for it" />;
  }
  const cite: Cite = (m) => {
    const to = anchorOf(m);
    setFocus(to);
    onTab(m.kind === "catalog" ? "facts" : "sources", { push: true, anchor: to });
  };
  const pictures = phone?.pictures ?? [];
  const open = (p: Picture) => {
    const i = pictures.findIndex((x) => pictureKey(x) === pictureKey(p));
    setViewing(i < 0 ? null : i);
  };
  const written = phone !== null && (phone.about.cells.some((c) => known(c)) || phone.spec.cells.some((c) => known(c)));

  return (
    <div
      className="@container flex min-w-0 flex-col gap-page-gap"
      data-testid={inPanel ? "panel-product" : "product"}
      data-product={id}
    >
      <ProductHead
        row={row}
        phone={phone}
        failed={phone === null && fetched.status === "error"}
        written={written}
        cite={cite}
        onOpen={open}
        onAll={() => onTab("photos", { push: true })}
      />
      {[...targets]
        .filter(([, r]) => r.status === "error")
        .map(([key, r]) => (
          <Failed key={key} error={r.error} onRetry={r.retry}>
            {key.slice("product/".length)}, whose sections and pictures this type shows, could not be read
          </Failed>
        ))}
      {phone !== null && written ? (
        <div className="grid grid-cols-1 gap-x-8 gap-y-page-gap @5xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
          <Account phone={phone} cite={cite} />
          <Notable phone={phone} cite={cite} />
        </div>
      ) : null}
      <ProductTabs
        row={row}
        detail={detail}
        phone={phone}
        read={fetched}
        tab={tab}
        focus={focus}
        cite={cite}
        onTab={onTab}
        onOpen={open}
      />
      {phone !== null ? <PictureViewer phone={phone} at={viewing} onAt={setViewing} model={row.model} /> : null}
    </div>
  );
}
