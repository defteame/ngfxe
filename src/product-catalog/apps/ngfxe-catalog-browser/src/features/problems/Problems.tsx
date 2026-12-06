// SPDX-License-Identifier: MPL-2.0
// The problems the server found reading the catalog (unreadable files, schema refusals, files that disagree, an index
// not regenerated after an edit), then what the catalog records as unfinished: product types without a photo, and
// `corrections.yaml`.

import { CircleCheckIcon } from "lucide-react";
import type { ReactNode } from "react";

import { StatusBadge } from "@ngfxe/ui-kit/components/status";
import {
  CellNote,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@ngfxe/ui-kit/components/table";

import { VERSION } from "../../model/generated/schema.ts";
import { href } from "../../model/routes.ts";
import { type Problem, cellOf } from "../../model/wire.ts";
import { agree, count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { Empty } from "../../shared/ui/Empty.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { Page } from "../../shared/ui/Page.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { Section } from "../../shared/ui/Section.tsx";
import { LINK, QUIET_LINK } from "../../shared/ui/links.ts";
import { RichText } from "../parts/index.ts";
import { Corrections } from "./Corrections.tsx";

const KINDS: Record<Problem["kind"], [title: string, about: ReactNode]> = {
  unreadable: ["Files that could not be read", "Not shown, or shown from what the index holds of them"],
  schema: [
    "What the schema would refuse",
    <>
      Shown as the file has it; <code>cargo xtask catalog check</code> stops on these
    </>,
  ],
  "between-files": [
    "Files that disagree",
    "A folder and the index, a product type and the inventory, a photo's record and its file",
  ],
  "stale-index": [
    "The index has not followed an edit",
    "The file is shown as it is; what the generator derives is from before the edit",
  ],
};

/** The server's text view of a problem's file (YAML or Markdown), or null. */
function fileHref(file: string): string | null {
  return /\.(yaml|md)$/.test(file) ? href.file(file) : null;
}

function ProblemRows({ problems }: { problems: readonly Problem[] }): ReactNode {
  return (
    <Table>
      <TableHeader>
        <TableRow>
          <TableHead keyed>Level</TableHead>
          <TableHead>Problem</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {problems.map((p, i) => {
          const to = fileHref(p.file);
          const where = p.at !== undefined && p.at !== "" ? `${p.file} at ${p.at}` : p.file;
          return (
            <TableRow key={i} data-level={p.level}>
              <TableCell keyed>
                <StatusBadge tone={p.level === "error" ? "error" : "warn"}>
                  {p.level === "error" ? "Error" : "Warning"}
                </StatusBadge>
              </TableCell>
              <TableCell>
                <span className="wrap-anywhere">
                  <RichText text={p.message} />
                </span>
                <CellNote>
                  <span className="font-mono wrap-anywhere">
                    {to === null ? (
                      where
                    ) : (
                      <a href={to} target="_blank" rel="noreferrer" className={QUIET_LINK}>
                        {where}
                      </a>
                    )}
                  </span>
                </CellNote>
              </TableCell>
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}

export function Problems(): ReactNode {
  const lookups = useLookups();
  const { index } = lookups;
  const noPhoto = lookups.products.filter((p) => cellOf(p, "photo") === "none");
  const noPhotoPhones = noPhoto.filter((p) => cellOf(p, "category") === "phone").length;
  const shared = lookups.products.filter((p) => cellOf(p, "photo") === "shared").length;
  const kinds = Object.keys(KINDS) as Problem["kind"][];
  return (
    <Page name="problems">
      <PageHead title="Problems" note={count(index.problems.length, "problem")} />
      <div className="flex flex-col gap-page-gap" data-testid="problems">
        {index.problems.length === 0 ? (
          <Empty title="No problems" icon={<CircleCheckIcon />}>
            Every file was read and holds to schema {VERSION}: {count(index.files.facts, "facts.yaml file")},{" "}
            {count(index.files.builds, "builds.yaml file")}, the inventory, the corrections, the sources and the index,
            read in {index.load_ms} ms.
          </Empty>
        ) : null}
        {kinds.map((kind) => {
          const of = index.problems.filter((p) => p.kind === kind);
          return of.length === 0 ? null : (
            <Section key={kind} title={KINDS[kind][0]} note={KINDS[kind][1]} data-problems={kind}>
              <ProblemRows problems={of} />
            </Section>
          );
        })}
        <Section title="Product types without a photo" note="Not a fault: what is still to be pictured">
          <p className="text-body">
            <Link to={href.products({ q: "no:photo" })} className={LINK}>
              {count(noPhoto.length, "product type")}
            </Link>{" "}
            of {lookups.products.length} {agree(noPhoto.length, "shows", "show")} no photo, and{" "}
            <Link
              to={href.products({
                q: "no:photo",
                facets: { category: { include: ["phone"], exclude: [] } },
                group: ["generation"],
              })}
              className={LINK}
            >
              {noPhotoPhones} of them {agree(noPhotoPhones, "is a phone", "are phones")}
            </Link>
            . {shared} more {agree(shared, "shows", "show")} a related type&rsquo;s picture.
          </p>
        </Section>
        {Object.entries(index.corrections).map(([key, rows]) => (
          <Corrections key={key} name={key} rows={rows} />
        ))}
      </div>
    </Page>
  );
}
