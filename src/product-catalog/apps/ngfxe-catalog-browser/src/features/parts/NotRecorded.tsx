// SPDX-License-Identifier: MPL-2.0
// A value the catalog does not record.

import type { ReactNode } from "react";

/** A value the catalog does not record: said so, where a blank or "None" would read as its absence. */
export function NotRecorded(): ReactNode {
  return <span className="text-muted-foreground">Not recorded</span>;
}
