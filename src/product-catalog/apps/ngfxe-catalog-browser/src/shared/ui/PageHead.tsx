// SPDX-License-Identifier: MPL-2.0
// A page's head: its crumbs (joined by " › "), its title (the page's `h2`, which the focus moves to as the page
// opens), a note beside it (a count), a line under it, and its actions at the end.

import { Fragment, type ReactNode } from "react";

export function PageHead({
  title,
  note,
  crumbs,
  sub,
  actions,
}: {
  title: ReactNode;
  note?: ReactNode;
  crumbs?: readonly ReactNode[];
  /** A line under the title. */
  sub?: ReactNode;
  actions?: ReactNode;
}): ReactNode {
  return (
    <header className="flex flex-col gap-1">
      {crumbs !== undefined && crumbs.length > 0 ? (
        <nav
          aria-label="Where this page is"
          className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-note text-muted-foreground"
        >
          {crumbs.map((c, i) => (
            <Fragment key={i}>
              {i > 0 ? <span aria-hidden="true">›</span> : null}
              {c}
            </Fragment>
          ))}
        </nav>
      ) : null}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h2
          tabIndex={-1}
          data-page-title=""
          className="min-w-0 font-heading text-page-title font-semibold tracking-tight outline-none"
        >
          {title}
        </h2>
        {note !== undefined ? <span className="text-note text-muted-foreground tabular-nums">{note}</span> : null}
        {actions !== undefined ? <div className="ml-auto flex flex-wrap items-center gap-2">{actions}</div> : null}
      </div>
      {sub !== undefined ? <div className="text-body text-muted-foreground">{sub}</div> : null}
    </header>
  );
}
