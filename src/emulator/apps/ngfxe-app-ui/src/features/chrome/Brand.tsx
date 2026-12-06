// SPDX-License-Identifier: MPL-2.0
// The app's name in every top bar: ngfxe's wordmark alone (the kit's: pixel lettering in 2 px cells, 16 px tall; the
// page's icon is the mark's place), the name as text for screen readers, and the environment's badges. Where the app is
// hosted beside its landing site (`site`), the name links back to it in the same tab. The word shows on every window;
// on a phone's, the badges take their short forms to leave it room (`./EnvBadge.tsx`).

import { memo } from "react";

import { Wordmark } from "@ngfxe/brand/wordmark";
import { siteName, siteOf } from "../../core/env";
import { pageEnv } from "../../core/flags";
import { EnvBadge } from "./EnvBadge";

/** The app's name, linking to the landing site where there is one. `badgesAway`: how many badges give way where the bar
 *  has no room (`./EnvBadge.tsx`). */
export const Brand = memo(function Brand({ badgesAway = 0 }: { badgesAway?: number }) {
  const site = siteOf(pageEnv());
  const words = (
    <>
      {/* the name as the wordmark, each cell 2 CSS px (54 × 16) */}
      <Wordmark className="h-4 w-[54px] shrink-0" />
      <span className="sr-only">ngfxe</span>
    </>
  );
  return (
    <span className="flex shrink-0 items-center gap-2 select-none">
      {site === null ? (
        words
      ) : (
        <a
          href={site}
          className="-mx-1 flex min-h-control-sm items-center gap-2 rounded-md px-1 text-foreground no-underline transition-colors hover:bg-hover"
          aria-label={`ngfxe's website, ${siteName(site)}`}
          title={`ngfxe's website, ${siteName(site)}`}
          data-site-link=""
        >
          {words}
        </a>
      )}
      <EnvBadge away={badgesAway} />
    </span>
  );
});
