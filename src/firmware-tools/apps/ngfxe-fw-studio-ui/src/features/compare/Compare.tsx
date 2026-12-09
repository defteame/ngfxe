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

/** The flash's first address, and its erase block. */
const FLASH = 0x0100_0000;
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

/** The erase blocks in the flash's order, those that differ marked; one opens in the hex view of the second image. */
function Blocks({ store, c }: { store: StudioStore; c: PhoneCompare }) {
  const differ = new Set(c.blocks);
  return (
    <div
      role="group"
      aria-label={`${c.blocks.length} of ${c.of_blocks} blocks differ`}
      className="flex h-5 w-full gap-px overflow-hidden rounded-sm ring-1 ring-border"
    >
      {Array.from({ length: c.of_blocks }, (_, i) => {
        const at = hex8(FLASH + i * BLOCK);
        return differ.has(i) ? (
          <button
            key={i}
            type="button"
            tabIndex={-1}
            title={`The block at ${at} differs`}
            aria-label={`The block at ${at}`}
            className="min-w-0 flex-1 bg-warning hover:bg-foreground"
            onClick={() => {
              store.getState().send({ type: "select", path: c.b, region: null });
              store.getState().send({ type: "hex_goto", text: at });
              store.getState().setTab("hex");
            }}
          />
        ) : (
          <span key={i} className="min-w-0 flex-1 bg-secondary" />
        );
      })}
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
      <Blocks store={store} c={c} />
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
