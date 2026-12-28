// SPDX-License-Identifier: MPL-2.0
// The environment's badge beside the app's name: its name outside prod (DEV, LOCAL), and *Overrides* when a flag's
// value comes from the address or this browser (`../../core/flags.ts`). Under 1280 px its icon alone (its word for
// screen readers and in its tooltip), so the wordmark keeps its room. Diagnostics says the rest
// (`../diagnostics/DiagnosticsDialog.tsx`).

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { cn } from "@ngfxe/ui-kit/utils";
import { SlidersHorizontalIcon } from "lucide-react";

import { overridden, pageEnv, pageFlags } from "../../core/flags";

/** How many badges show (0, 1 or 2). */
function badgeCount(): number {
  const env = pageEnv();
  return (env !== null && env.env !== "prod" ? 1 : 0) + (overridden(pageFlags()) ? 1 : 0);
}

/** The environment's badges: its name outside prod, and *Overrides* when one applies; nothing otherwise. `away`: how
 *  many give way where the bar has no room (`./giveWay.ts`): 1 *Overrides*, 2 both (Diagnostics still shows them). With
 *  none left it takes no room, nor the gap beside the name. */
export function EnvBadge({ away = 0 }: { away?: number }) {
  const env = pageEnv();
  const over = overridden(pageFlags());
  const name = env !== null && env.env !== "prod" ? env.env.toUpperCase() : null;
  if (badgeCount() === 0) return null;
  const none = away >= (name === null ? 1 : 2);
  return (
    <span className={cn("flex items-center gap-1", none && "hidden")} data-env-badge={env?.env ?? ""}>
      {name !== null ? (
        <Badge variant="warning" size="note">
          {name}
        </Badge>
      ) : null}
      {over ? (
        <Badge
          variant="outline"
          size="note"
          title="Flags overridden (see Diagnostics)"
          className={away >= 1 ? "hidden" : undefined}
        >
          <SlidersHorizontalIcon aria-hidden="true" className="size-4 @7xl/page:hidden" />
          <span className="@max-7xl/page:sr-only">Overrides</span>
        </Badge>
      ) : null}
    </span>
  );
}
