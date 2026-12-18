// SPDX-License-Identifier: MPL-2.0
// The permanent memory's records: each one's reference, what it is for where that was measured, its length, place and page;
// and, asked for, those no longer live. A record's bytes are its node's, which the Hex view shows.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useStore } from "zustand";

import type { PhoneRecord, PhoneRecords, RecordState, SelectionView } from "@ngfxe/fw-studio-client";
import { Badge, badgeGround } from "@ngfxe/ui-kit/components/badge";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { SearchField } from "@ngfxe/ui-kit/components/search-field";
import { cn } from "@ngfxe/ui-kit/utils";

import { hex8 } from "../../model/format";
import { recordItems, recordNode, STATES } from "../../model/phone";
import type { StudioStore } from "../../store/store";
import { Waiting } from "../views";
import { Chip } from "./Chip";
import { FEW_ROWS, Rows } from "./Rows";

/** Narrower than this (CSS px), a record is two lines. */
const TWO_LINES = 560;

const COLUMNS = "grid w-full grid-cols-[6rem_minmax(0,1fr)_5.5rem_6rem_3rem_5.5rem] items-center gap-3";

/** The states' order in the filters. */
const ORDER: readonly RecordState[] = ["live", "older-copy", "deleted", "unfinished"];

/** One record's state. */
const STATE: Record<RecordState, string> = {
  live: "Live",
  "older-copy": "Older copy",
  deleted: "Deleted on the phone",
  unfinished: "Not finished",
};

function Table({ store, s, table }: { store: StudioStore; s: SelectionView; table: PhoneRecords }) {
  const [filter, setFilter] = useState("");
  const [states, setStates] = useState<ReadonlySet<RecordState>>(() => new Set<RecordState>(["live"]));
  const box = useRef<HTMLDivElement>(null);
  const [two, setTwo] = useState(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const look = () => {
      setTwo(el.clientWidth > 0 && el.clientWidth < TWO_LINES);
    };
    look();
    const sized = typeof ResizeObserver === "function" ? new ResizeObserver(look) : null;
    sized?.observe(el);
    return () => sized?.disconnect();
  }, []);
  const items = recordItems(table, filter, states);
  const chosen = items.findIndex((r) => recordNode(table, r) === s.path);
  const generation = (r: PhoneRecord) => table.pages[r.page]?.generation ?? 0;
  const knownAs = (r: PhoneRecord) => table.uses.find((u) => u.record === r.record);
  const basis = (r: PhoneRecord) => {
    const u = knownAs(r);
    return u && `${u.words}: measured on ${u.measured ? "this build" : "another build of these phones"}`;
  };
  return (
    <div ref={box} className="flex flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <SearchField
          size="sm"
          className="min-w-40 flex-1 @xl:max-w-72"
          aria-label="Filter the records"
          placeholder="158/73, an address or a use"
          clearLabel="Clear the filter"
          value={filter}
          onValueChange={setFilter}
        />
        {ORDER.map((state) => (
          <Chip
            key={state}
            words={STATES[state]}
            count={table.records.filter((r) => r.state === state).length}
            on={states.has(state)}
            onChange={(on) => {
              const next = new Set(states);
              if (on) next.add(state);
              else next.delete(state);
              setStates(next);
            }}
          />
        ))}
      </div>
      {items.length === 0 ? (
        <div>
          <Empty variant="row">No record matches the filters.</Empty>
        </div>
      ) : (
        <div className="flex flex-1 contain-size" style={{ minHeight: FEW_ROWS }}>
          <Rows
            label="Records"
            items={items}
            height={two ? 48 : 28}
            head={
              two ? null : (
                <div className="border-b px-3 py-1.5 text-note text-muted-foreground" aria-hidden="true">
                  <div className={COLUMNS}>
                    <span>Record</span>
                    <span>Known as</span>
                    <span className="text-right">Length</span>
                    <span>Address</span>
                    <span className="text-right">Page</span>
                    <span className="text-right">Generation</span>
                  </div>
                </div>
              )
            }
            chosen={chosen}
            keyOf={(r) => String(r.address)}
            onChoose={(r) => {
              store.getState().send({ type: "select", path: recordNode(table, r), region: null });
            }}
            onOpen={() => {
              store.getState().setTab("hex");
            }}
          >
            {(r, on) =>
              two ? (
                <span role="gridcell" className="flex min-w-0 flex-1 flex-col">
                  <span className={cn("truncate tabular-nums", r.state === "deleted" && "line-through")}>
                    {[r.name, knownAs(r)?.words, `${r.len} B`].filter((x) => x !== undefined).join(" · ")}
                  </span>
                  <span
                    className={cn("truncate text-note tabular-nums", on ? "text-foreground" : "text-muted-foreground")}
                  >
                    {[hex8(r.address), `page ${r.page}`, ...(r.state === "live" ? [] : [STATE[r.state]])].join(" · ")}
                  </span>
                </span>
              ) : (
                <span className={COLUMNS}>
                  <span
                    role="gridcell"
                    className={cn("truncate tabular-nums", r.state === "deleted" && "line-through")}
                  >
                    {r.name}
                  </span>
                  <span role="gridcell" className="flex min-w-0 items-center gap-2" title={basis(r)}>
                    <span className={cn("truncate", on ? "text-foreground" : "text-muted-foreground")}>
                      {knownAs(r)?.words}
                    </span>
                    {r.state === "live" ? null : (
                      <span className={on ? badgeGround : "flex shrink-0"}>
                        <Badge variant="outline">{STATE[r.state]}</Badge>
                      </span>
                    )}
                  </span>
                  <span role="gridcell" className="text-right tabular-nums">{`${r.len} B`}</span>
                  <span role="gridcell" className="font-mono text-note">
                    {hex8(r.address)}
                  </span>
                  <span role="gridcell" className="text-right tabular-nums">
                    {r.page}
                  </span>
                  <span role="gridcell" className="text-right tabular-nums">
                    {generation(r)}
                  </span>
                </span>
              )
            }
          </Rows>
        </div>
      )}
    </div>
  );
}

export function Records({ store, s }: { store: StudioStore; s: SelectionView }) {
  const records = useStore(store, (st) => st.records);
  const asked = records.state !== "not_asked";
  useEffect(() => {
    if (!asked) store.getState().send({ type: "records" });
  }, [store, asked, s.image]);
  if (records.state === "failed")
    return (
      <p className="text-body text-destructive">{`The records could not be read: ${records.error?.message ?? ""}`}</p>
    );
  if (!records.value) return <Waiting text="Reading the records…" />;
  return <Table key={records.value.path} store={store} s={s} table={records.value} />;
}
