// SPDX-License-Identifier: MPL-2.0
// One thing's bytes in two images, side by side where the view has the room, else one above the other: the rows that
// differ with one more around them, the bytes that differ marked.

import { useEffect, useState } from "react";
import { useStore } from "zustand";

import type { PhoneCompare } from "@ngfxe/fw-studio-client";
import { cn } from "@ngfxe/ui-kit/utils";

import { differing, type DiffRow } from "../../model/compare";
import { count, lastSegment } from "../../model/format";
import type { StudioStore } from "../../store/store";

/** The most rows drawn: past them a comparison is read in the hex view. */
const MOST = 200;
/** Bytes a row. */
const COLS = 16;

/** `blob`'s bytes, once read. */
function useBytes(blob: Blob | null): Uint8Array | null {
  const [got, setGot] = useState<{ of: Blob; bytes: Uint8Array } | null>(null);
  useEffect(() => {
    if (blob === null) return;
    let gone = false;
    void blob.arrayBuffer().then((b) => {
      if (!gone) setGot({ of: blob, bytes: new Uint8Array(b) });
    });
    return () => {
      gone = true;
    };
  }, [blob]);
  return got !== null && got.of === blob ? got.bytes : null;
}

function Line({ row, side }: { row: DiffRow; side: "a" | "b" }) {
  return (
    <div className="flex whitespace-pre" role="row">
      <span className="text-muted-foreground" role="rowheader">
        {`${row.at.toString(16).toUpperCase().padStart(5, "0")}  `}
      </span>
      {row.cells.map((c, i) => {
        const v = c[side];
        return (
          <span key={i} role="gridcell" className={cn(c.a !== c.b && v !== null && "bg-warning-tint font-strong")}>
            {`${v === null ? "  " : v.toString(16).toUpperCase().padStart(2, "0")}${i === COLS - 1 ? "" : " "}`}
          </span>
        );
      })}
    </div>
  );
}

export function Pair({
  store,
  opened,
  report,
}: {
  store: StudioStore;
  opened: { title: string; a: string | null; b: string | null };
  /** The comparison it is of: a new answer asks for the bytes again. */
  report: PhoneCompare;
}) {
  const pair = useStore(store, (s) => s.pair);
  const { a, b, title } = opened;
  useEffect(() => {
    store.getState().wantPair(a, b);
    return () => {
      store.setState({ pair: null });
    };
  }, [store, a, b, report]);
  const [x, y] = [pair?.a ?? null, pair?.b ?? null];
  const [left, right] = [useBytes(x?.bytes ?? null), useBytes(y?.bytes ?? null)];
  const side = (s: "a" | "b") => ({ of: s === "a" ? a : b, got: s === "a" ? x : y, image: report[s] });
  const sides = (["a", "b"] as const).map((s) => ({ s, ...side(s) })).filter((s) => s.of !== null);
  const problems = sides.filter((s) => s.got?.problem != null);
  const ready = (a === null || left !== null) && (b === null || right !== null);
  const rows = ready ? differing(left, right, COLS) : [];
  return (
    <section aria-label={title} className="flex min-w-0 flex-col gap-2 rounded-lg border p-3" data-pair="">
      <h4 className="text-body font-strong wrap-anywhere">{title}</h4>
      {problems.map((p) => (
        <p key={p.s} className="text-body text-muted-foreground">
          {`${lastSegment(p.image)}: ${p.got?.problem ?? ""}`}
        </p>
      ))}
      {ready ? (
        <>
          <div className="grid min-w-0 grid-cols-2 gap-4 @max-4xl:grid-cols-1">
            {sides.map((s) => (
              <div key={s.s} className="min-w-0">
                <p className="text-note text-muted-foreground">{lastSegment(s.image)}</p>
                <div
                  role="table"
                  aria-label={`${title} in ${lastSegment(s.image)}`}
                  className="overflow-x-auto font-mono text-note tabular-nums"
                >
                  {rows.slice(0, MOST).map((r) => (
                    <Line key={r.at} row={r} side={s.s} />
                  ))}
                </div>
              </div>
            ))}
          </div>
          {rows.length > MOST ? (
            <p className="text-note text-muted-foreground">{`${count(rows.length - MOST, "row")} more differ.`}</p>
          ) : null}
          {sides.length === 2 ? null : (
            <p className="text-note text-muted-foreground">
              {`Only in ${sides[0] === undefined ? "one image" : lastSegment(sides[0].image)}.`}
            </p>
          )}
        </>
      ) : null}
    </section>
  );
}
