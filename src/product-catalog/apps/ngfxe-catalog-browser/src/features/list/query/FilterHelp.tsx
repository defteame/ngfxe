// SPDX-License-Identifier: MPL-2.0
// How to write a filter: the query language's forms, each an example that fills the box. In a narrow dialog each
// example stands over its meaning.

import type { ReactNode } from "react";

import {
  CellNote,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@ngfxe/ui-kit/components/table";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { BAND } from "../../../shared/ui/links.ts";

const EXAMPLES: [written: string, means: string][] = [
  ["6610", "Free text: names, type designators, aliases, chips, part names and numbers"], // not-a-model-name: an example
  ['family:upp soc:"UPP8M v3*"', "A field has a value; * is any run of characters; quote a value with a space"],
  ["family:upp,wd2", "One of several values"],
  ["has:camera -category:terminal", "Carries hardware of a kind; a leading - negates"],
  ["year>=2003 builds>0", "Numbers compare; year:2003..2005 is a range"],
  ["released>=2004-Q2", "Dates compare at the precision written: 2004, 2004-Q2, 2004-06, 2004-06-17"],
  ["no:photo has:firmware", "Nothing there; something there"],
  ["rf:hlga618a OR rf:helgo73a", "Alternatives; brackets group: (a OR b) -c"],
  ["ui~s40", "A field's value contains a text"],
  ['parts.display~"130x130"', "A fact cell's statements contain a text"],
  ["text:torch", "Every statement and note holds a text"],
];

export function FilterHelp({
  open,
  onClose,
  onTry,
}: {
  open: boolean;
  onClose: () => void;
  /** Puts an example in the box. */
  onTry: (query: string) => void;
}): ReactNode {
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Writing a filter"
      description="Words search; field:value terms filter; terms side by side must all hold. Choose an example to try it."
      size="form"
    >
      <div className="@container/help">
        <Table data-testid="filter-help">
          <TableHeader>
            <TableRow>
              <TableHead keyed>Written</TableHead>
              <TableHead className="@max-md/help:hidden">Holds where</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {EXAMPLES.map(([written, means]) => (
              <TableRow key={written}>
                <TableCell keyed className="@max-md/help:w-auto @max-md/help:whitespace-normal">
                  <TextLink asChild className={BAND}>
                    <button type="button" className="font-mono whitespace-nowrap" onClick={() => onTry(written)}>
                      {written}
                    </button>
                  </TextLink>
                  <CellNote className="@md/help:hidden">{means}</CellNote>
                </TableCell>
                <TableCell className="@max-md/help:hidden">
                  <span className="text-muted-foreground">{means}</span>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </div>
      <p className="mt-4 text-note text-muted-foreground">
        The fields are the columns: start typing a name and the box offers them, with each field&rsquo;s values after
        its colon. The filters and the query hold together, and all of it is in the address, so a bookmark keeps a view.
      </p>
    </Dialog>
  );
}
