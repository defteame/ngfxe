// SPDX-License-Identifier: MPL-2.0
// Two to five product types side by side, in three parts: the specification, Hardware (the short readings and the
// inventory items by kind) and every fact cell. Rows that differ say so and can be shown alone. The address holds the
// ids and the part (`?ids=A,B&part=hardware`); a page showing the compare set follows it in every tab. Wider than its
// window, the table scrolls across: its cut edges fade (`useScrollEdges`), the key column's while scrolled, the far
// side's while there is more.

import { ScaleIcon } from "lucide-react";
import { type PointerEvent, type ReactNode, useMemo, useState } from "react";

import { Button, buttonVariants } from "@ngfxe/ui-kit/components/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";

import { type Phone, inheritsFrom, phoneOf } from "../../model/account.ts";
import { moved, stepped } from "../../model/compare.ts";
import { type Column, cellLines, differing, kindLines, readingLines, specLines } from "../../model/compareRows.ts";
import { cellsOf } from "../../model/facts.ts";
import { sectionTitle } from "../../model/fields.ts";
import { SECTIONS } from "../../model/generated/schema.ts";
import { productKey } from "../../model/keys.ts";
import { COMPARE_PARTS, type ComparePart, type Route, href } from "../../model/routes.ts";
import type { ProductDetail } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { useLookups, useResources } from "../../store/hooks.ts";
import { useCompare, useComparedIds } from "../../store/prefs.ts";
import { dragFrom } from "../../shared/lib/drag.ts";
import { navigate } from "../../shared/lib/router.ts";
import { useScrollEdges } from "../../shared/lib/scrollEdges.ts";
import { Empty } from "../../shared/ui/Empty.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { WithPanel } from "../panel/index.ts";
import { EvidenceTag } from "../parts/index.ts";
import { ColumnHead } from "./ColumnHead.tsx";
import { type CompareLine, CompareTable, type Group } from "./CompareTable.tsx";

const PART_WORDS: Record<ComparePart, string> = {
  spec: "Specification",
  hardware: "Hardware",
  cells: "Every fact cell",
};

/** A pointer's least travel before a press on a head becomes a drag, CSS pixels. */
const DRAG = 5;

export function ComparePage({ route }: { route: Extract<Route, { page: "compare" }> }): ReactNode {
  return (
    <WithPanel panel={route} hrefOf={(panel) => href.compare(route.ids, route.part, panel)}>
      <div data-page="compare" className="flex min-h-0 min-w-0 flex-1 flex-col">
        <Compare route={route} />
      </div>
    </WithPanel>
  );
}

function Compare({ route }: { route: Extract<Route, { page: "compare" }> }): ReactNode {
  const lookups = useLookups();
  const compare = useCompare();
  const [onlyDiffering, setOnlyDiffering] = useState(false);
  const { part, open, tab } = route;
  const there = (ids: readonly string[], p: ComparePart = part) => href.compare(ids, p, { open, tab });
  const listed = useComparedIds(route.ids, (ids) => navigate(there(ids), { replace: true }));
  /** Writes a change made here (a move, a removal) to the set and the address. */
  const apply = (next: readonly string[]) => {
    compare.replace(next);
    navigate(there(next), { replace: true });
  };
  // a dragged column shows where it would drop; the order is written on the drop
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const ids = drag === null ? listed : moved(listed, drag.from, drag.to);
  const [said, setSaid] = useState("");
  // the table's scroller, and which of its edges cut what it holds
  const [scroller, setScroller] = useState<HTMLDivElement | null>(null);
  const edges = useScrollEdges(scroller);
  const write = (next: readonly string[], id: string) => {
    apply(next);
    setSaid(`${id}: column ${next.indexOf(id) + 1} of ${next.length}`);
  };

  const rows = useMemo(() => ids.map((id) => lookups.productById.get(id)), [ids, lookups]);
  // the compared types' files, and the models they inherit from (`same_as`)
  const reads = useResources(ids.filter((id) => lookups.productById.has(id)).map(productKey));
  const details = useMemo(() => ids.map((id) => reads.get(productKey(id))?.value ?? null), [ids, reads]);
  const inherited = useMemo(
    () => [...new Set(details.flatMap((d) => (d === null ? [] : inheritsFrom(d.facts))))].sort(),
    [details],
  );
  const targets = useResources(inherited.map(productKey));
  const columns = useMemo(
    () =>
      ids.map((_, i): Column => {
        const d = details[i] ?? null;
        const phone: Phone | null =
          d === null
            ? null
            : phoneOf(
                d,
                new Map<string, ProductDetail | null>(
                  inheritsFrom(d.facts).map((t) => [t, targets.get(productKey(t))?.value ?? null]),
                ),
              );
        return { row: rows[i], spec: phone?.spec ?? null, cells: d?.facts == null ? null : new Map(cellsOf(d.facts)) };
      }),
    [ids, rows, details, targets],
  );
  const known = rows.filter((r) => r !== undefined);

  if (known.length < 2) {
    const missing = ids.filter((id) => !lookups.productById.has(id));
    return (
      <div className="flex flex-1 flex-col gap-page-gap px-pad pt-4 pb-6">
        <PageHead title="Compare" />
        <Empty
          title="Choose two to five product types"
          icon={<ScaleIcon />}
          action={
            <Link to={href.products()} className={buttonVariants({ variant: "outline" })}>
              To the products
            </Link>
          }
        >
          Press Select in the list and tick them, or use Add to comparison on a product type&rsquo;s page. This page
          follows what is chosen, in this tab or another.
          {missing.length > 0 ? ` ${missing.join(", ")}: no such product type.` : ""}
        </Empty>
      </div>
    );
  }

  const failureOf = (i: number) => {
    const id = ids[i] ?? "";
    const own = reads.get(productKey(id));
    if (own?.status === "error") return { read: own, failed: `${id} could not be read` };
    for (const t of inheritsFrom(details[i]?.facts ?? null)) {
      const read = targets.get(productKey(t));
      if (read?.status === "error") return { read, failed: `${t}, whose sections ${id} shows, could not be read` };
    }
    return null;
  };
  const groups: Group[] =
    part === "spec"
      ? [
          {
            title: "Specification",
            lines: specLines(columns, lookups.productCatalogue).map((l) => ({ ...l, as: "spec" as const })),
          },
        ]
      : part === "hardware"
        ? [
            {
              title: "Short readings",
              lines: readingLines(columns, lookups.productCatalogue).map((l) => ({ ...l, as: "field" as const })),
            },
            {
              title: "What each carries",
              lines: kindLines(columns, lookups.index.inventory.kinds).map((l) => ({ ...l, as: "kind" as const })),
            },
          ]
        : SECTIONS.map((section) => ({
            title: sectionTitle(section),
            lines: cellLines(columns)
              .filter((l) => l.section === section)
              .map((l): CompareLine => ({ ...l, as: "cell" })),
          }));
  const { differ, of } = differing(groups.flatMap((g) => g.lines));
  const loading = [...reads.values(), ...targets.values()].some((r) => r.status === "loading");
  const unwritten = ids.filter((_, i) => {
    const spec = columns[i]?.spec;
    return spec != null && !spec.cells.some((c) => c.statements.some((s) => s.value !== null));
  });
  const press = (e: PointerEvent<HTMLTableCellElement>, from: number) => {
    if (e.button !== 0 || !e.isPrimary || e.pointerType !== "mouse" || listed.length < 2) return;
    // a press in its menu, drawn elsewhere, reaches the head through React's tree: it is the menu's
    if (!e.currentTarget.contains(e.target as Node)) return;
    // its menu and its links act on a click; a drag from anywhere else on the head moves the column
    if ((e.target as HTMLElement).closest("button") !== null) return;
    const heads = e.currentTarget.parentElement?.querySelectorAll<HTMLElement>("th[data-compare]") ?? [];
    const slots = [...heads].map((th) => th.getBoundingClientRect());
    const order = listed;
    const x0 = e.clientX;
    let to: number | null = null;
    dragFrom(
      e,
      (dx, dy) => {
        if (to === null && Math.hypot(dx, dy) < DRAG) return;
        const i = slots.findIndex((r) => x0 + dx < r.right);
        const at = i < 0 ? slots.length - 1 : i;
        if (at === to) return;
        to = at;
        setDrag({ from, to: at });
      },
      (dropped) => {
        setDrag(null);
        if (to === null) return;
        // the click that ends a drag opens nothing
        const swallow = (c: MouseEvent) => {
          c.preventDefault();
          c.stopPropagation();
        };
        window.addEventListener("click", swallow, { capture: true, once: true });
        window.setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
        if (dropped && to !== from) write(moved(order, from, to), order[from] ?? "");
      },
    );
  };

  return (
    <>
      <div className="shrink-0 px-pad pt-4 pb-3">
        <PageHead title="Compare" note={count(ids.length, "product type")} />
      </div>
      <Tabs
        value={part}
        onValueChange={(v) => {
          const next = COMPARE_PARTS.find((p) => p === v);
          if (next !== undefined) navigate(there(ids, next), { replace: true });
        }}
        fill
        className="flex-1"
        data-testid="compare"
      >
        <div className="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 px-pad">
          <TabsList variant="line" aria-label="What is compared" className="w-auto">
            {COMPARE_PARTS.map((p) => (
              <TabsTrigger key={p} value={p} asChild>
                <Link to={there(ids, p)} replace data-part={p}>
                  {PART_WORDS[p]}
                </Link>
              </TabsTrigger>
            ))}
          </TabsList>
          <Button
            variant="outline"
            size="sm"
            aria-pressed={onlyDiffering}
            onClick={() => setOnlyDiffering(!onlyDiffering)}
          >
            Only rows that differ
          </Button>
          <span className="text-note text-muted-foreground tabular-nums" data-testid="differing">
            {differ} of {count(of, "row")} differ{loading ? " · reading the facts…" : ""}
          </span>
          <span className="sr-only" aria-live="polite" data-testid="order-said">
            {said}
          </span>
          {part === "spec" && unwritten.length > 0 ? (
            <p className="basis-full text-note text-muted-foreground" data-testid="unwritten">
              Not written yet for {unwritten.join(", ")}: every cell is unknown <EvidenceTag evidence="[U]" />. Hardware
              and Every fact cell compare the catalog&rsquo;s engineering record.
            </p>
          ) : null}
        </div>
        <div className="relative flex min-h-0 flex-1 flex-col">
          <TabsContent ref={setScroller} value={part}>
            <CompareTable
              ids={ids}
              groups={groups}
              onlyDiffering={onlyDiffering}
              scrolled={edges.start}
              heads={ids.map((id, i) => (
                <ColumnHead
                  key={id}
                  id={id}
                  row={rows[i]}
                  at={i}
                  n={ids.length}
                  dragging={drag !== null && drag.to === i}
                  failure={failureOf(i)}
                  onPress={(e) => press(e, i)}
                  onStep={(by) => write(stepped(listed, id, by), id)}
                  onRemove={() => apply(listed.filter((x) => x !== id))}
                />
              ))}
            />
          </TabsContent>
          {/* the far side's cut, faded while there is more, clear of the scrollbars */}
          {edges.end ? (
            <span
              aria-hidden="true"
              data-fade="end"
              className="pointer-events-none absolute top-0 w-6 bg-linear-to-l from-background to-transparent"
              style={{ right: edges.bar.right, bottom: edges.bar.bottom }}
            />
          ) : null}
        </div>
      </Tabs>
    </>
  );
}
