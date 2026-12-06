// SPDX-License-Identifier: MPL-2.0
// Where a file is kept, as a note: what holds it (`lead`: "In this browser:"), then its path in the code face, which
// may break after each "/" or "\" (inside a name only where the name alone is wider than the line), so a long path
// wraps at its folders. `inline` makes it a span, for a line inside a control's words.

import { Fragment } from "react";

import { cn } from "../utils";

/** A path's line. */
function PathLine({
  lead,
  path,
  inline = false,
  className,
}: {
  lead?: string;
  path: string;
  inline?: boolean;
  className?: string;
}) {
  const parts = path.split(/(?<=[/\\])/);
  const Line = inline ? "span" : "p";
  return (
    <Line
      data-slot="path-line"
      className={cn("min-w-0 text-note wrap-break-word text-muted-foreground", inline && "block", className)}
    >
      {lead === undefined ? null : <span>{lead} </span>}
      <span className="font-mono">
        {parts.map((p, i) => (
          <Fragment key={i}>
            {p}
            {i < parts.length - 1 ? <wbr /> : null}
          </Fragment>
        ))}
      </span>
    </Line>
  );
}

export { PathLine };
