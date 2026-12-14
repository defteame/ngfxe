// SPDX-License-Identifier: MPL-2.0
// The selection's details: its identity, its interpretation, a die region's facts, the diagnostics. A phone's NOR as
// read off the chip says where its flash image is: its view `@die`, which a person exports to make a phone of it.

import { useStore } from "zustand";

import type { DieRegion, Fetched, IdentifyRecord, PackFacts, SelectionView } from "@ngfxe/fw-studio-client";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@ngfxe/ui-kit/components/table";
import { cn } from "@ngfxe/ui-kit/utils";
import {
  count,
  dieLine,
  hex,
  hex8,
  integrityBadge,
  kindText,
  originText,
  outcomeText,
  sizeText,
  verdictText,
} from "../../model/format";
import type { StudioStore } from "../../store/store";
import { verdictClass } from "./tones";
import { Field } from "./Field";
import { Grouped } from "./Grouped";
import { Grid } from "./Grid";
import { Section } from "./Section";
import { Waiting } from "./Waiting";
import { DiagnosticsTable } from "./DiagnosticsTable";

function Identity({ id, sized }: { id: Fetched<IdentifyRecord>; sized: boolean }) {
  if (id.state === "not_asked" && !sized) {
    return <p className="text-body text-muted-foreground">No bytes to identify</p>;
  }
  if (id.state === "failed" && id.error) {
    return <p className="text-body text-destructive">{`${id.error.status}: ${id.error.message}`}</p>;
  }
  const r = id.value;
  if (id.state !== "done" || !r) return <Waiting text="Identifying…" />;
  const p = r.phoenix;
  const m = r.mcu;
  return (
    <Grid label="Identity">
      <Field k="Format">{r.format ?? "None recognised"}</Field>
      <Field k="Outcome">{r.outcome}</Field>
      <Field k="Privacy">{r.privacy}</Field>
      {r.size != null ? <Field k="Bytes">{sizeText(r.size)}</Field> : null}
      {r.sha256 != null ? (
        <Field k="SHA-256" mono>
          <Grouped hex={r.sha256} />
        </Field>
      ) : null}
      {p ? (
        <>
          <Field k="Phoenix role">{p.role}</Field>
          <Field k="Records">{p.records}</Field>
          <Field k="Container outcome">{p.outcome}</Field>
          <Field k="C2" mono>
            {p.c2 ?? ""}
          </Field>
          <Field k="C3" mono>
            {p.c3.join(", ")}
          </Field>
          <Field k="CPU space">{`${p.cpu_base ?? "-"} + ${p.cpu_len === null ? "-" : sizeText(p.cpu_len)}`}</Field>
          <Field k="Erase areas" mono>
            {p.erase_areas.map(([a, b]) => `${a} .. ${b}`).join(", ")}
          </Field>
        </>
      ) : null}
      {m ? (
        <>
          <Field k="MCU identity">
            {"error" in m.identity
              ? m.identity.error
              : `${m.identity.product} ${m.identity.version} ${m.identity.date} (block ${m.identity.va})`}
          </Field>
          <Field k="Entry">{`${m.entry.target ?? "-"} (word ${m.entry.word ?? "-"})`}</Field>
          <Field k="MCU span">{sizeText(m.span)}</Field>
          <Field k="PPM base" mono>
            {m.ppm_base ?? "-"}
          </Field>
          <Field k="MCU checksum">
            {"error" in m.checksum
              ? m.checksum.error
              : `stored ${m.checksum.stored}, computed ${m.checksum.computed} over [${m.checksum.range[0]}, ${m.checksum.range[1]}]: ${m.checksum.verdict}`}
          </Field>
          <Field k="Canonical texts" mono>{`${m.e1.ident} · ${m.e1.entry} · ${m.e1.ppm}`}</Field>
        </>
      ) : null}
      {r.pack ? <Pack p={r.pack} /> : null}
    </Grid>
  );
}

/** A pack's line: a language pack's letter and banner, never the phone's identity, or a content pack's files. */
function Pack({ p }: { p: PackFacts }) {
  if (p.kind === "content") return <Field k="Content pack">{count(p.files ?? 0, "file")}</Field>;
  return (
    <Field k="Language pack">
      {`${p.letter ?? "no letter"} · ${p.banner.join(" · ")} · ${count(p.languages.length, "language")}`}
    </Field>
  );
}

/** The format of a phone's whole NOR as read off the chip, its MCU in the stored form. */
const STORED_NOR = "phone.dct4-nor-stored";

/** Where a NOR as read keeps its flash image: its view `@die`, which ngfxe runs once exported and imported. */
function StoredNor({ store, path }: { store: StudioStore; path: string }) {
  return (
    <Callout>
      <div className="flex flex-col items-start gap-2">
        <p>
          Read off the chip: the MCU is stored scrambled, as the phone keeps it. Its flash image is below it (@die):
          export that, then in ngfxe choose New from flash image › Import flash image to make a phone of it.
        </p>
        <Button
          variant="outline"
          size="sm"
          onClick={() => store.getState().send({ type: "select", path: `${path}!/@die`, region: null })}
        >
          Show its flash image
        </Button>
      </div>
    </Callout>
  );
}

function Interpretation({ s }: { s: SelectionView }) {
  if (s.info_error) {
    return <p className="text-body text-destructive">{`${s.info_error.status}: ${s.info_error.message}`}</p>;
  }
  const i = s.record.info;
  if (!i) return <Waiting text="Interpreting…" />;
  const f = i.format;
  return (
    <>
      <Grid label="Interpretation">
        {f ? (
          <>
            <Field k="Format">{`${f.id} (confidence ${f.confidence}, ${f.fit}, at ${hex(f.at)})`}</Field>
            {f.evidence.map((ev, k) => (
              <Field key={k} k="  Evidence">
                {`${ev.what}${ev.at ? ` at ${hex(ev.at.start)}..${hex(ev.at.end)}` : ""}`}
              </Field>
            ))}
          </>
        ) : (
          <Field k="Format">None recognised</Field>
        )}
        <Field k="Outcome">{outcomeText(i.outcome)}</Field>
        <Field k="Integrity">{`${i.integrity.state} (${integrityBadge(i.integrity)})`}</Field>
        <Field k="Facets">{i.facets.join(", ")}</Field>
        {i.children !== null ? <Field k="Children">{i.children}</Field> : null}
        <Field k="Privacy (effective)">{i.privacy}</Field>
      </Grid>
      {i.integrity.checks.length > 0 ? (
        <div className="mt-2">
          <Table aria-label="Integrity checks">
            <TableHeader>
              <TableRow>
                <TableHead keyed>Check</TableHead>
                <TableHead keyed>Verdict</TableHead>
                <TableHead>Where</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {i.integrity.checks.map((c, k) => (
                <TableRow key={k}>
                  <TableCell keyed>{c.kind}</TableCell>
                  <TableCell keyed>
                    <span className={verdictClass(c.verdict)}>{verdictText(c.verdict)}</span>
                  </TableCell>
                  <TableCell>
                    <span className="font-mono text-note">
                      {c.span ? `${hex(c.span.range.start)}..${hex(c.span.range.end)}` : ""}
                    </span>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      ) : null}
    </>
  );
}

function RegionFacts({ r, node }: { r: DieRegion; node: string }) {
  const len = r.range.end - r.range.start;
  return (
    <div className="flex flex-col gap-2">
      <h2 className="font-heading text-title font-semibold tracking-tight">{`${r.label} of ${node}`}</h2>
      <Grid label="Region">
        <Field k="Kind">{r.kind}</Field>
        <Field k="Address" mono>{`${hex8(r.address)} .. ${hex8(r.address + len)}`}</Field>
        <Field k="Node offsets" mono>{`${hex(r.range.start)} .. ${hex(r.range.end)}`}</Field>
        <Field k="Size">{sizeText(len)}</Field>
        <Field k="Privacy">{r.privacy}</Field>
        <Field k="Measured">{r.note}</Field>
      </Grid>
    </div>
  );
}

export function Details({ store }: { store: StudioStore }) {
  const s = useStore(store, (st) => st.selection);
  if (!s) return <p className="text-body text-muted-foreground">Select a node in the explorer.</p>;
  const r = s.record;
  if (s.region !== null) {
    const reg = s.die.value?.regions[s.region];
    return reg ? <RegionFacts r={reg} node={r.name} /> : null;
  }
  const die = s.die.value;
  const line = die ? dieLine(die) : null;
  return (
    <div className="flex flex-col gap-2">
      <div>
        <h2 className="font-heading text-title font-semibold tracking-tight">{r.name}</h2>
        <p className="font-mono text-note break-all text-muted-foreground">{r.path}</p>
      </div>
      <Grid label="Node">
        <Field k="Kind">{kindText(r)}</Field>
        {r.size !== null ? <Field k="Size">{sizeText(r.size)}</Field> : null}
        <Field k="Privacy">{r.privacy}</Field>
        <Field k="Origin">{originText(r)}</Field>
        <Field k="Depth">{r.depth}</Field>
      </Grid>
      {r.info?.format?.id === STORED_NOR ? <StoredNor store={store} path={r.path} /> : null}
      <Section title="Identity">
        <Identity id={s.identify} sized={r.size !== null} />
      </Section>
      <Section title="Interpretation">
        <Interpretation s={s} />
      </Section>
      {line ? <p className={cn("text-body", line.ok ? "text-success" : "text-destructive")}>{line.text}</p> : null}
      <Section title={`Diagnostics (${s.diagnostics.length})`} open={s.diagnostics.length > 0}>
        <DiagnosticsTable items={s.diagnostics} />
      </Section>
    </div>
  );
}
