// SPDX-License-Identifier: MPL-2.0
// A count in a table's cell, a link to the list of what it counts.

import type { ReactNode } from "react";

import { Link } from "../../shared/ui/Link.tsx";
import { CELL_LINK } from "../../shared/ui/links.ts";

export function CountLink({ n, to }: { n: number; to: string }): ReactNode {
  return (
    <Link to={to} className={CELL_LINK}>
      <span className="tabular-nums">{n.toLocaleString("en")}</span>
    </Link>
  );
}
