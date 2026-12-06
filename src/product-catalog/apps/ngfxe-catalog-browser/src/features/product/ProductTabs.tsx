// SPDX-License-Identifier: MPL-2.0
// A product type's engineering record in tabs (`?tab=`), on its page and in the side panel, each with its count.

import { FileWarningIcon } from "lucide-react";
import type { ReactNode } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";

import type { Phone, Picture } from "../../model/account.ts";
import { int, map, strs } from "../../model/facts.ts";
import { href } from "../../model/routes.ts";
import { PRODUCT_TABS, type ProductTab } from "../../model/tabs.ts";
import { type ProductDetail, type ProductRow, cellOf } from "../../model/wire.ts";
import { type Resource, useLookups } from "../../store/hooks.ts";
import { Count } from "../../shared/ui/Count.tsx";
import { Empty } from "../../shared/ui/Empty.tsx";
import { Failed } from "../../shared/ui/Failed.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { Waiting } from "../../shared/ui/Waiting.tsx";
import type { Cite } from "./Markers.tsx";
import { BuildsTab } from "./tabs/BuildsTab.tsx";
import { FactsTab } from "./tabs/FactsTab.tsx";
import { HardwareTab } from "./tabs/HardwareTab.tsx";
import { PhotosTab } from "./tabs/PhotosTab.tsx";
import { QuestionsTab } from "./tabs/QuestionsTab.tsx";
import { RelationsTab, relationsCount } from "./tabs/RelationsTab.tsx";
import { SourcesTab } from "./tabs/SourcesTab.tsx";

const NAMES: Record<ProductTab, string> = {
  facts: "Facts",
  photos: "Photos",
  hardware: "Hardware",
  builds: "Builds",
  relations: "Relations",
  questions: "Questions",
  sources: "Sources",
};

/** A tab's count; null where it waits for the type's files. */
function countOf(
  t: ProductTab,
  row: ProductRow,
  detail: ProductDetail | null,
  phone: Phone | null,
  products: readonly ProductRow[],
): number | null {
  switch (t) {
    case "facts":
      return int(cellOf(row, "statements"));
    case "photos":
      return phone === null ? null : phone.pictures.length;
    case "hardware":
      return int(cellOf(row, "hardware_count"));
    case "builds":
      return int(cellOf(row, "builds")) ?? 0;
    case "relations":
      return detail === null ? null : relationsCount(detail, row, products);
    case "questions":
      return (int(cellOf(row, "conflicts")) ?? 0) + (int(cellOf(row, "questions")) ?? 0);
    case "sources":
      return phone === null
        ? null
        : phone.citations.web.length +
            phone.citations.others.length +
            strs(map(detail?.facts?.sources).documents).length;
  }
}

export function ProductTabs({
  row,
  detail,
  phone,
  read,
  tab,
  focus,
  cite,
  onTab,
  onOpen,
}: {
  row: ProductRow;
  detail: ProductDetail | null;
  phone: Phone | null;
  /** The type's own read, for its state. */
  read: Resource<ProductDetail>;
  tab: ProductTab;
  /** The element a marker leads to, marked. */
  focus: string | null;
  cite: Cite;
  onTab: (tab: ProductTab) => void;
  onOpen: (picture: Picture) => void;
}): ReactNode {
  const { id } = row;
  const lookups = useLookups();
  const body = (): ReactNode => {
    if (detail === null || phone === null) {
      return read.status === "error" ? (
        <Failed error={read.error} onRetry={read.retry}>
          {id} could not be read
        </Failed>
      ) : (
        <Waiting>Reading {id}…</Waiting>
      );
    }
    if (detail.facts === null && tab !== "builds" && tab !== "sources") {
      return (
        <Empty
          title="Its facts.yaml could not be read"
          icon={<FileWarningIcon />}
          action={
            <Link to={href.problems()} className={buttonVariants({ variant: "outline" })}>
              See the problems
            </Link>
          }
        >
          The Problems page says why. What is above is from the catalog&rsquo;s index.
        </Empty>
      );
    }
    switch (tab) {
      case "facts":
        return <FactsTab detail={detail} row={row} phone={phone} focus={focus} />;
      case "photos":
        return <PhotosTab phone={phone} detail={detail} model={row.model} onOpen={onOpen} />;
      case "hardware":
        return <HardwareTab detail={detail} row={row} />;
      case "builds":
        return <BuildsTab detail={detail} />;
      case "relations":
        return <RelationsTab detail={detail} row={row} />;
      case "questions":
        return <QuestionsTab detail={detail} row={row} />;
      case "sources":
        return <SourcesTab detail={detail} phone={phone} focus={focus} cite={cite} />;
    }
  };
  return (
    <Tabs
      value={tab}
      onValueChange={(v) => {
        const next = PRODUCT_TABS.find((t) => t === v);
        if (next !== undefined) onTab(next);
      }}
      className="gap-4"
    >
      <TabsList variant="line" aria-label="This product type">
        {PRODUCT_TABS.map((t) => {
          const n = countOf(t, row, detail, phone, lookups.products);
          return (
            <TabsTrigger key={t} value={t} data-tab={t}>
              {NAMES[t]}
              {n !== null ? <Count n={n} /> : null}
            </TabsTrigger>
          );
        })}
      </TabsList>
      <TabsContent value={tab}>{body()}</TabsContent>
    </Tabs>
  );
}
