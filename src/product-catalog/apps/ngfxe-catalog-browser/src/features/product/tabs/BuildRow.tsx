// SPDX-License-Identifier: MPL-2.0
// A build's row in the Builds tab, and what it unfolds to: where its version and date were read, its images, its DSP
// programs, its block table and the packages that carry it.

import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { TableCell, TableRow } from "@ngfxe/ui-kit/components/table";
import { formatSize } from "@ngfxe/ui-kit/format";

import { buildDate, formatPartialDate } from "../../../model/dates.ts";
import { int, maps, str, strs, text } from "../../../model/facts.ts";
import type { Decrypt } from "../../../model/generated/schema.ts";
import type { Yaml, YamlMap } from "../../../model/wire.ts";
import { useLookups } from "../../../store/hooks.ts";
import { NotRecorded, ProductLink } from "../../parts/index.ts";
import { Digest } from "./Digest.tsx";

/** What each decrypt state means. */
const DECRYPT: Readonly<Record<string, string>> = {
  plain: "Not encrypted",
  supported: "Decrypted, and the checksum closes",
  partial: "Decrypted, with no checksum to hold it to",
  refused: "Left encrypted",
  "not-attempted": "An image the tools do not decrypt",
} satisfies Record<Decrypt, string>;

/** The columns a build's row spans, its fold's included. */
export const BUILD_COLUMNS = 10;

const none = <span className="text-muted-foreground">None</span>;

export function BuildRow({
  build,
  self,
  open,
  onToggle,
}: {
  build: YamlMap;
  /** The product type whose tab this is. */
  self: string;
  open: boolean;
  onToggle: () => void;
}): ReactNode {
  const lookups = useLookups();
  const id = text(build.build);
  const date = str(build.date);
  const iso = date === null ? null : buildDate(date);
  const decrypt = text(build.decrypt);
  const images = maps(build.images);
  const programs = maps(build.dsp_programs);
  const packages = maps(build.packages);
  const size = (v: Yaml | undefined) => (
    <span className="text-muted-foreground tabular-nums">{formatSize(int(v) ?? 0)}</span>
  );
  return (
    <>
      <TableRow data-build={id} data-open={open}>
        <TableCell>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={open ? "Fold this build" : "Unfold this build"}
            aria-expanded={open}
            onClick={onToggle}
          >
            {open ? <ChevronDownIcon aria-hidden="true" /> : <ChevronRightIcon aria-hidden="true" />}
          </Button>
        </TableCell>
        <TableCell>
          <span className="font-mono">{str(build.version)}</span>
        </TableCell>
        <TableCell keyed>
          <span className="tabular-nums">{iso !== null ? formatPartialDate(iso) : date}</span>
        </TableCell>
        <TableCell>
          <Badge variant={decrypt === "refused" ? "destructive" : "outline"}>{decrypt}</Badge>
        </TableCell>
        <TableCell>
          <span className="flex flex-wrap gap-x-2">
            {strs(build.designators).map((d) =>
              d !== self && lookups.productById.has(d) ? (
                <ProductLink key={d} id={d} />
              ) : (
                <span key={d} className="font-mono text-note whitespace-nowrap text-muted-foreground">
                  {d}
                </span>
              ),
            )}
          </span>
        </TableCell>
        <TableCell>
          <span className="font-mono text-note">{strs(build.asic_ids).join(" ")}</span>
        </TableCell>
        <TableCell keyed>{images.map((i) => text(i.role)).join(", ")}</TableCell>
        <TableCell keyed>{programs.map((p) => text(p.slot)).join(", ")}</TableCell>
        <TableCell>
          <span className="tabular-nums">{packages.length}</span>
        </TableCell>
        <TableCell>
          <Digest value={id} />
        </TableCell>
      </TableRow>
      {open ? (
        <TableRow data-fold={id}>
          <TableCell />
          <TableCell colSpan={BUILD_COLUMNS - 1}>
            <div className="grid grid-cols-1 gap-x-8 gap-y-3 pb-2 text-note @5xl:grid-cols-2">
              <div className="flex min-w-0 flex-col gap-2">
                <KeyValueList>
                  <KeyValue label="Decrypt">{DECRYPT[decrypt] ?? decrypt}</KeyValue>
                  {str(build.version_source) !== null ? (
                    <KeyValue label="Version read from">{text(build.version_source)}</KeyValue>
                  ) : null}
                  {date !== null ? <KeyValue label="Date as printed">{date}</KeyValue> : null}
                  <KeyValue label="Block table">
                    {str(build.block_table) === null ? <NotRecorded /> : <Digest value={text(build.block_table)} />}
                  </KeyValue>
                </KeyValueList>
                <SectionLabel>Images</SectionLabel>
                {images.map((i, n) => (
                  <span key={n} className="flex flex-wrap items-center gap-x-3">
                    <span className="w-12 font-strong">{text(i.role)}</span>
                    {str(i.name) === null ? <NotRecorded /> : <span className="font-mono">{str(i.name)}</span>}
                    {size(i.size)}
                    <span className="text-muted-foreground">{text(i.decrypt)}</span>
                    <Digest value={text(i.sha256)} />
                  </span>
                ))}
                <SectionLabel>DSP programs</SectionLabel>
                {programs.length === 0 ? none : null}
                {programs.map((p, n) => (
                  <span key={n} className="flex flex-wrap items-center gap-x-3">
                    <span className="w-12 font-strong">{text(p.slot)}</span>
                    <span className="font-mono">{str(p.at) === null ? "" : `at ${text(p.at)}`}</span>
                    {size(p.size)}
                    <span className="text-muted-foreground">Code ID</span>
                    <Digest value={text(p.code_id)} />
                  </span>
                ))}
              </div>
              <div className="flex min-w-0 flex-col gap-2">
                <SectionLabel>Packages that carry it</SectionLabel>
                {packages.map((p, n) => (
                  <span key={n} className="flex flex-wrap items-center gap-x-3">
                    <span className="font-mono break-all">{text(p.file)}</span>
                    {size(p.size)}
                    <Digest value={text(p.sha256)} />
                  </span>
                ))}
              </div>
            </div>
          </TableCell>
        </TableRow>
      ) : null}
    </>
  );
}
