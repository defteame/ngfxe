// SPDX-License-Identifier: MPL-2.0
// Two phones' flash images, or one phone's at two times, held against each other: how much changed in a line, the erase
// blocks that differ, the files and the records added, removed and changed. The records a phone writes again at every
// start stand folded, apart from what was done on it. A record or a file both images have opens to its bytes side by side.

import { ArrowLeftRightIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useStore } from "zustand";

import type { Change, ComparedFile, ComparedRecord, PhoneCompare } from "@ngfxe/fw-studio-client";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@ngfxe/ui-kit/components/table";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { changesWords, changeWords } from "../../model/compare";
import { count, hex8, human, lastSegment } from "../../model/format";
import type { StudioStore } from "../../store/store";
import { Waiting } from "../views";
import { Pair } from "./Pair";

/** The NOR's erase block. */
const BLOCK = 0x1_0000;

const TONE: Record<Change, "success" | "destructive" | "warning"> = {
  added: "success",
  removed: "destructive",
  changed: "warning",
};

/** What is opened below the tables: a record or a file, its bytes in each image. */
interface Opened {
  title: string;
  a: string | null;
  b: string | null;
}

/** A memory's erase blocks as the second image has them: its node, the first block's address, a block's bytes. */
interface Memory {
  path: string;
  base: number;
  block: number;
  blocks: readonly number[];
  of: number;
}

/** A strip's most cells: a memory of more blocks has a few to a cell. */
const CELLS = 256;

/** The erase blocks in the flash's order, those that differ marked, a few to a cell in a large memory; one opens in the hex
 *  view of the second image, at the first block of the cell that differs. */
function Blocks({ store, m, what }: { store: StudioStore; m: Memory; what: string }) {
  const differ = new Set(m.blocks);
  const per = Math.max(1, Math.ceil(m.of / CELLS));
  return (
    <div
      role="group"
      aria-label={`${m.blocks.length} of ${m.of} ${what} differ`}
      className="flex h-5 w-full min-w-0 gap-px overflow-hidden rounded-sm ring-1 ring-border"
    >
      {Array.from({ length: Math.ceil(m.of / per) }, (_, k) => {
        const held = Array.from({ length: Math.min(per, m.of - k * per) }, (_, j) => k * per + j);
        const first = held.find((i) => differ.has(i));
        if (first === undefined) return <span key={k} className="min-w-0 flex-1 bg-secondary" />;
        const at = hex8(m.base + first * m.block);
        const n = held.filter((i) => differ.has(i)).length;
        const from = hex8(m.base + k * per * m.block);
        return (
          <button
            key={k}
            type="button"
            tabIndex={-1}
            title={per === 1 ? `The block at ${at} differs` : `${n} of the ${per} blocks from ${from} differ`}
            aria-label={`The block at ${at}`}
            className="min-w-0 flex-1 bg-warning hover:bg-foreground"
            onClick={() => {
              store.getState().send({ type: "select", path: m.path, region: null });
              store.getState().send({ type: "hex_goto", text: at });
              store.getState().setTab("hex");
            }}
          />
        );
      })}
    </div>
  );
}

/** The NOR's blocks, and of phones with a NAND its blocks under them, each strip named. */
function MemoryBlocks({ store, c }: { store: StudioStore; c: PhoneCompare }) {
  const nor: Memory = { path: c.b, base: c.base, block: BLOCK, blocks: c.blocks, of: c.of_blocks };
  const nand = c.nand ?? null;
  if (nand === null) return <Blocks store={store} m={nor} what="blocks" />;
  const strip = (name: string, m: Memory, what: string) => (
    <div className="flex items-center gap-3">
      <span className="w-12 shrink-0 text-note text-muted-foreground">{name}</span>
      <Blocks store={store} m={m} what={what} />
    </div>
  );
  return (
    <div className="flex flex-col gap-1.5">
      {strip("NOR", nor, "NOR blocks")}
      {strip(
        "NAND",
        { path: nand.b, base: 0, block: nand.block, blocks: nand.blocks, of: nand.of_blocks },
        "NAND blocks",
      )}
    </div>
  );
}

function Sizes({ a, b }: { a: string | null; b: string | null }) {
  return (
    <span className="text-muted-foreground tabular-nums">
      {a === null ? b : b === null || a === b ? a : `${a} → ${b}`}
    </span>
  );
}

/** A row's first cell: what became of it. */
function Became({ change }: { change: Change }) {
  return (
    <TableCell keyed>
      <Badge variant={TONE[change]}>{changeWords(change)}</Badge>
    </TableCell>
  );
}

function Heading({ children }: { children: ReactNode }) {
  return <h3 className="font-heading text-section-title font-semibold">{children}</h3>;
}

/** A name that opens its bytes in both images. */
function Open({ opened, onOpen, children }: { opened: boolean; onOpen: () => void; children: ReactNode }) {
  return (
    <TextLink asChild tone="quiet">
      <button
        type="button"
        aria-expanded={opened}
        className={cn("text-left wrap-anywhere", opened && "font-strong")}
        onClick={onOpen}
      >
        {children}
      </button>
    </TextLink>
  );
}

function FileRows({
  files,
  opened,
  onOpen,
}: {
  files: readonly ComparedFile[];
  opened: Opened | null;
  onOpen: (o: Opened) => void;
}) {
  const size = (n: number | null) => (n === null ? null : human(n));
  return (
    <Table aria-label="Files that differ">
      <TableHeader>
        <TableRow>
          <TableHead keyed>Change</TableHead>
          <TableHead>File</TableHead>
          <TableHead keyed>Size</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {files.map((f, i) => (
          <TableRow key={i}>
            <Became change={f.change} />
            <TableCell>
              <Open
                opened={opened !== null && opened.a === f.a && opened.b === f.b}
                onOpen={() => {
                  onOpen({ title: f.name, a: f.a, b: f.b });
                }}
              >
                {f.name}
              </Open>
            </TableCell>
            <TableCell keyed>
              <Sizes a={size(f.size_a)} b={size(f.size_b)} />
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}

function RecordRows({
  c,
  records,
  label,
  opened,
  onOpen,
}: {
  c: PhoneCompare;
  records: readonly ComparedRecord[];
  label: string;
  opened: Opened | null;
  onOpen: (o: Opened) => void;
}) {
  const size = (n: number | null) => (n === null ? null : `${n} B`);
  return (
    <Table aria-label={label}>
      <TableHeader>
        <TableRow>
          <TableHead keyed>Change</TableHead>
          <TableHead keyed>Record</TableHead>
          <TableHead>Known as</TableHead>
          <TableHead keyed>Length</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {records.map((r) => (
          <TableRow key={r.name}>
            <Became change={r.change} />
            <TableCell keyed>
              <Open
                opened={opened !== null && opened.a === r.a && opened.b === r.b}
                onOpen={() => {
                  onOpen({ title: `Record ${r.name}`, a: r.a, b: r.b });
                }}
              >
                {r.name}
              </Open>
            </TableCell>
            <TableCell>
              <span className="text-muted-foreground">{c.uses.find((u) => u.record === r.record)?.words}</span>
            </TableCell>
            <TableCell keyed>
              <Sizes a={size(r.len_a)} b={size(r.len_b)} />
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}

function Report({ store, c }: { store: StudioStore; c: PhoneCompare }) {
  const [opened, setOpened] = useState<Opened | null>(null);
  const open = (o: Opened) => {
    setOpened(opened !== null && opened.a === o.a && opened.b === o.b ? null : o);
  };
  const done = c.records.filter((r) => !r.start_up);
  const starts = c.records.filter((r) => r.start_up);
  const pair = opened === null ? null : <Pair store={store} opened={opened} report={c} />;
  const ofFile = opened !== null && c.files.some((f) => f.a === opened.a && f.b === opened.b);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <div className="flex items-start gap-2">
          <h2 className="min-w-0 font-heading text-title font-semibold tracking-tight wrap-anywhere">
            {`${lastSegment(c.a)} → ${lastSegment(c.b)}`}
          </h2>
          <Tip tip="The other way round">
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="Compare the other way round"
              onClick={() => {
                store.getState().send({ type: "compare", a: c.b, b: c.a });
              }}
            >
              <ArrowLeftRightIcon />
            </Button>
          </Tip>
        </div>
        <p className="text-body text-muted-foreground tabular-nums">{changesWords(c)}</p>
      </div>
      {c.same_firmware ? null : (
        <Callout variant="warning">The images hold different firmware: most of what differs is the firmware's.</Callout>
      )}
      <MemoryBlocks store={store} c={c} />
      <section aria-label="Files" className="flex flex-col gap-2">
        <Heading>Files</Heading>
        {c.files.length === 0 ? (
          <p className="text-body text-muted-foreground">The same in both.</p>
        ) : (
          <>
            <FileRows files={c.files} opened={opened} onOpen={open} />
            {ofFile ? pair : null}
          </>
        )}
      </section>
      <section aria-label="Records" className="flex flex-col gap-2">
        <Heading>Records</Heading>
        {done.length === 0 ? (
          <p className="text-body text-muted-foreground">The same in both.</p>
        ) : (
          <RecordRows c={c} records={done} label="Records that differ" opened={opened} onOpen={open} />
        )}
        {ofFile ? null : pair}
        {starts.length === 0 ? null : (
          <Collapsible
            variant="plain"
            open={false}
            summary={`${count(starts.length, "record")} the phone writes again at each start`}
          >
            <RecordRows c={c} records={starts} label="Records written at each start" opened={opened} onOpen={open} />
          </Collapsible>
        )}
      </section>
    </div>
  );
}

export function Compare({ store }: { store: StudioStore }) {
  const compare = useStore(store, (s) => s.compare);
  if (compare.state === "failed")
    return (
      <p className="text-body text-destructive">{`The images could not be compared: ${compare.error?.message ?? ""}`}</p>
    );
  if (!compare.value) return <Waiting text="Comparing…" />;
  return <Report key={`${compare.value.a} ${compare.value.b}`} store={store} c={compare.value} />;
}
