// SPDX-License-Identifier: MPL-2.0
// A die's report: its regions' strip and table, its checks, its facts in pairs. The regions' table puts each region's
// measure on a line under its row where the view is too narrow for a column of its own, and its privacy there too
// where the view is a phone's width, as a check's detail.

import { Fragment, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useStore } from "zustand";

import type { DieReport } from "@ngfxe/fw-studio-client";

import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableNote,
  TableRow,
} from "@ngfxe/ui-kit/components/table";
import { cn } from "@ngfxe/ui-kit/utils";
import { dieKind, count, hex8, sizeText, verdictText } from "../../model/format";
import type { StudioStore } from "../../store/store";
import { regionColor, verdictClass } from "./tones";
import { Waiting } from "./Waiting";
import { PageStrip } from "./PageStrip";
import { Strip } from "./Strip";

function Pairs({ title, rows }: { title: string; rows: [string, ReactNode][] }) {
  return (
    <div>
      <h3 className="font-heading text-section-title font-semibold">{title}</h3>
      <KeyValueList aria-label={title}>
        {rows.map(([k, v]) => (
          <KeyValue key={k} label={k}>
            {v}
          </KeyValue>
        ))}
      </KeyValueList>
    </div>
  );
}

/** Narrower than this (CSS px), the view puts a region's measure under its row: a fifth column would leave its words a
 *  few letters wide. */
const MEASURE_UNDER = 672;

/** Narrower than this (CSS px), a region's privacy joins its measure under its row, and a region's name and size may
 *  take two lines (the size before its "("); a check's detail goes under its row: four columns kept on one line are
 *  wider than a phone. */
const PRIVACY_UNDER = 480;

/** `ref`'s box's width (0 until it is laid out). */
function useBoxWidth(ref: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const look = () => {
      setWidth(el.clientWidth);
    };
    look();
    if (typeof ResizeObserver !== "function") return;
    const sized = new ResizeObserver(look);
    sized.observe(el);
    return () => {
      sized.disconnect();
    };
  }, [ref]);
  return width;
}

/** The regions' table: each region's name (a link to it), address, size, privacy and what was measured, in a column of
 *  its own where the view has room, else on a line under its row. */
function Regions({ die, chosen, onPick }: { die: DieReport; chosen: number | null; onPick: (i: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const width = useBoxWidth(box);
  const under = width > 0 && width < MEASURE_UNDER;
  const tight = width > 0 && width < PRIVACY_UNDER;
  const heads = tight
    ? ["Region", "Address", "Size"]
    : under
      ? ["Region", "Address", "Size", "Privacy"]
      : ["Region", "Address", "Size", "Privacy", "Measured"];
  /** What stands under a region's row: its privacy where it has no column, then its measure. */
  const below = (r: DieReport["regions"][number]) =>
    [tight ? r.privacy : "", under ? r.note : ""].filter((x) => x !== "").join(" · ");
  return (
    <div ref={box} className="min-w-0">
      <Table aria-label="Regions" data-measure={under ? "under" : "column"} data-privacy={tight ? "under" : "column"}>
        <TableHeader>
          <TableRow>
            {heads.map((h) => (
              <TableHead key={h} keyed={h !== "Measured" && !(tight && (h === "Region" || h === "Size"))}>
                {h === "Size" ? <span className="block text-right">{h}</span> : h}
              </TableHead>
            ))}
          </TableRow>
        </TableHeader>
        <TableBody>
          {die.regions.map((r, i) => (
            <Fragment key={i}>
              <TableRow joined={below(r) !== ""}>
                <TableCell keyed={!tight}>
                  {/* the chosen region: its swatch ringed as on the strip, its name strong */}
                  <span className="flex items-center gap-2">
                    <span
                      aria-hidden="true"
                      className={cn(
                        "size-2.5 shrink-0 rounded-sm",
                        chosen === i ? "ring-2 ring-foreground" : "ring-1 ring-border",
                      )}
                      style={{ background: regionColor(r.kind) }}
                    />
                    <TextLink asChild tone="quiet">
                      <button
                        type="button"
                        aria-current={chosen === i ? "true" : undefined}
                        className="inline text-left aria-[current=true]:font-strong"
                        onClick={() => {
                          onPick(i);
                        }}
                      >
                        {r.label}
                      </button>
                    </TextLink>
                  </span>
                </TableCell>
                <TableCell keyed>
                  <span className="font-mono text-note">{hex8(r.address)}</span>
                </TableCell>
                <TableCell keyed={!tight}>
                  <span className="block text-right tabular-nums">{sizeText(r.range.end - r.range.start)}</span>
                </TableCell>
                {tight ? null : <TableCell keyed>{r.privacy}</TableCell>}
                {under ? null : (
                  <TableCell>
                    <span className="text-muted-foreground">{r.note}</span>
                  </TableCell>
                )}
              </TableRow>
              {below(r) !== "" ? <TableNote span={heads.length}>{below(r)}</TableNote> : null}
            </Fragment>
          ))}
        </TableBody>
      </Table>
    </div>
  );
}

/** The die's checks: each one's id, verdict and weight, and its detail in a column of its own where the view has room,
 *  else on a line under its row. */
function Checks({ die }: { die: DieReport }) {
  const box = useRef<HTMLDivElement>(null);
  const width = useBoxWidth(box);
  const tight = width > 0 && width < PRIVACY_UNDER;
  return (
    <div ref={box} className="min-w-0">
      <h3 className="font-heading text-section-title font-semibold">Die checks</h3>
      <Table aria-label="Die checks" data-detail={tight ? "under" : "column"}>
        <TableBody>
          {die.checks.map((c) => (
            <Fragment key={c.id}>
              <TableRow joined={tight && c.detail !== ""}>
                <TableCell keyed>
                  <span className="font-mono text-note">{c.id}</span>
                </TableCell>
                <TableCell keyed>
                  <span className={cn("font-strong", verdictClass(c.verdict, c.required))}>
                    {verdictText(c.verdict)}
                  </span>
                </TableCell>
                <TableCell keyed>
                  <span className="text-muted-foreground">{c.required ? "required" : "advisory"}</span>
                </TableCell>
                {tight ? null : <TableCell>{c.detail}</TableCell>}
              </TableRow>
              {tight && c.detail !== "" ? <TableNote span={3}>{c.detail}</TableNote> : null}
            </Fragment>
          ))}
        </TableBody>
      </Table>
    </div>
  );
}

export function Die({ store }: { store: StudioStore }) {
  const s = useStore(store, (st) => st.selection);
  if (!s)
    return <p className="text-body text-muted-foreground">Select a DCT-4 die, an MCU image or one of their regions.</p>;
  const d = s.die;
  if (d.state === "loading") return <Waiting text="Mapping…" />;
  if (d.state === "failed") {
    return (
      <p className="text-body text-muted-foreground">{`Not a DCT-4 die or MCU image: ${d.error?.message ?? ""}`}</p>
    );
  }
  const die = d.value;
  if (!die) return <p className="text-body text-muted-foreground">Not a DCT-4 die or MCU image</p>;
  const pick = (i: number) => {
    store.getState().send({ type: "select", path: s.path, region: i });
  };
  return (
    <div className="flex flex-col gap-3">
      <h2 className="font-heading text-title font-semibold tracking-tight">
        {`${s.record.name} — a DCT-4 ${dieKind(die)} of ${sizeText(die.size)} at ${hex8(die.base)}`}
      </h2>
      <Strip die={die} selected={s.region} onPick={pick} />
      {s.image === s.path ? <PageStrip store={store} image={s.path} /> : null}
      <Regions die={die} chosen={s.region} onPick={pick} />
      <Checks die={die} />
      {die.window ? (
        <Pairs
          title="Window"
          rows={[
            ["Kind", die.window.kind],
            ["Length", sizeText(die.window.len)],
            ["Banner", die.window.banner.join(" / ")],
            ["Letter", die.window.letter],
            ["Chunks", `${die.window.chunks} (${die.window.bad_sums} bad sums)`],
            ["Languages", die.window.languages],
          ]}
        />
      ) : null}
      {die.pmm ? (
        <Pairs
          title="Permanent memory"
          rows={[
            ["Devices", die.pmm.devices],
            ["Slots", die.pmm.slots],
            ["Pages", die.pmm.used_pages],
            ["Records", die.pmm.records],
            ["Payload", sizeText(die.pmm.payload_bytes)],
            ["Types", die.pmm.types],
            ["Findings", `${count(die.pmm.errors, "error")}, ${count(die.pmm.warnings, "warning")}`],
          ]}
        />
      ) : null}
      {die.fm ? (
        <div>
          <h3 className="font-heading text-section-title font-semibold">FileManager</h3>
          <p className="text-body">
            {`${die.fm.objects} objects: ${die.fm.folders} folders, ${die.fm.files} files with data (${sizeText(die.fm.bytes)})`}
          </p>
          {s.image === null ? null : (
            <p className="text-body">
              <TextLink asChild>
                <button
                  type="button"
                  onClick={() => {
                    store.getState().setContents("files");
                    store.getState().setTab("contents");
                  }}
                >
                  Show the files
                </button>
              </TextLink>
            </p>
          )}
        </div>
      ) : null}
    </div>
  );
}
