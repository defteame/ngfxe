// SPDX-License-Identifier: MPL-2.0
// The engine's diagnostics as a table: each one's level, where it is, what it says.

import type { DiagnosticDto } from "@ngfxe/fw-studio-client";

import { Table, TableBody, TableCell, TableRow } from "@ngfxe/ui-kit/components/table";
import { cn } from "@ngfxe/ui-kit/utils";
import { lastSegment } from "../../model/format";

/** A list of diagnostics (the node's, or all of them). */
export function DiagnosticsTable({ items }: { items: readonly DiagnosticDto[] }) {
  if (items.length === 0) return <p className="text-body text-muted-foreground">None</p>;
  return (
    <Table aria-label="Diagnostics">
      <TableBody>
        {items.map((d, i) => (
          <TableRow key={i}>
            <TableCell keyed>
              <span
                className={cn(
                  d.severity === "error"
                    ? "text-destructive"
                    : d.severity === "warning"
                      ? "text-warning"
                      : "text-muted-foreground",
                )}
              >
                {d.severity}
              </span>
            </TableCell>
            <TableCell keyed>
              <span className="font-mono text-note">{d.code}</span>
            </TableCell>
            <TableCell>{d.message}</TableCell>
            <TableCell>
              <span className="text-muted-foreground">{d.path ? lastSegment(d.path) : ""}</span>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}
