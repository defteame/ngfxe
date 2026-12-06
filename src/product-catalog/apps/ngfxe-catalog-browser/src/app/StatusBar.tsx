// SPDX-License-Identifier: MPL-2.0
// The bar under the page: the catalog's folder and when it was read, always; and only what is out of the usual: the
// event stream down ("Not connected": an edit shows once it is back), and the problems, a link to them.

import type { ReactNode } from "react";

import { StatusDot } from "@ngfxe/ui-kit/components/status";
import { cn } from "@ngfxe/ui-kit/utils";

import { href } from "../model/routes.ts";
import { count } from "../model/words.ts";
import { useCatalog } from "../store/context.tsx";
import { useLive } from "../store/hooks.ts";
import { Link } from "../shared/ui/Link.tsx";
import { QUIET_LINK } from "../shared/ui/links.ts";

/** A path's last two parts, enough to tell which catalog it is. */
function shortPath(path: string): string {
  const parts = path.split("/").filter((p) => p !== "");
  return parts.length <= 2 ? path : `…/${parts.slice(-2).join("/")}`;
}

export function StatusBar(): ReactNode {
  const index = useCatalog((s) => s.reading?.lookups.index ?? null);
  const live = useLive();
  if (index === null) return <footer className="h-chrome-status-bar shrink-0 hairline-t" />;
  const errors = index.problems.filter((p) => p.level === "error").length;
  const when = new Date(index.loaded_at);
  const root = index.root_path.replaceAll("\\", "/");
  return (
    <footer
      aria-label="Status"
      data-testid="status"
      data-reading={index.reading}
      className="flex h-chrome-status-bar min-w-0 shrink-0 items-center gap-3 overflow-hidden px-3 pt-px text-note whitespace-nowrap text-muted-foreground hairline-t select-none"
    >
      {/* the whole folder where the bar has room, else its last parts; one line, cut at its end */}
      <span className="hidden min-w-0 truncate font-mono @5xl/page:block" title={root}>
        {root}
      </span>
      <span className="min-w-0 truncate font-mono @5xl/page:hidden" title={root}>
        {shortPath(root)}
      </span>
      <span className="shrink-0">
        Read <time dateTime={index.loaded_at}>{when.toLocaleTimeString()}</time>
      </span>
      {live === "off" ? (
        <span className="flex shrink-0 items-center gap-1.5 text-foreground" role="status" data-testid="not-connected">
          <StatusDot tone="warn" />
          Not connected
        </span>
      ) : null}
      {index.problems.length > 0 ? (
        <Link
          to={href.problems()}
          className={cn(QUIET_LINK, "ml-auto shrink-0", errors > 0 ? "text-destructive" : "text-muted-foreground")}
        >
          {count(index.problems.length, "problem")}
        </Link>
      ) : null}
    </footer>
  );
}
