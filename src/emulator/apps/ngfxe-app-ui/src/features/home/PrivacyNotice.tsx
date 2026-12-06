// SPDX-License-Identifier: MPL-2.0
// Home's privacy notice, first on the page: in a browser, one sentence (`../../model/privacy/notice.ts`'s
// `shortNotice`): ngfxe runs entirely in this browser, and what uses a server, as the page can send it (the phone's
// internet where it names ngfxe's gateway, flash image downloads, the anonymous counts where the Settings menu offers
// them). Short, so it never folds; its words
// held to a reading measure, no word alone on their last line. Shown for a moment, it counts as seen, and the phone's
// view does not show it again (`../../store/privacy.ts`); Privacy in the top bar says it whole. The desktop app shows
// none: no server stands between it and the internet, and its top bar's Privacy has its own words.

import { ShieldCheckIcon } from "lucide-react";
import { useEffect } from "react";

import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { PRIVACY_TITLE, shortNotice } from "../../model/privacy/notice";
import { countsOffered, privacyPlace } from "../../model/privacy/place";
import { useAppStore } from "../../store/context";

/** How long the notice stands on Home before it counts as seen, ms. */
export const SEEN_AFTER_MS = 500;

/** A browser's notice: its sentence after its title, the shield before them. */
function BrowserNotice({ place }: { place: "web" | "local" }) {
  const store = useAppStore();
  // seen once it has stood a moment: Home drawn for an instant on the way to a phone (a *Try it* link) is no notice
  // shown
  useEffect(() => {
    const t = setTimeout(() => {
      store.getState().notePrivacy("home");
    }, SEEN_AFTER_MS);
    return () => {
      clearTimeout(t);
    };
  }, [store]);
  // the counts named where the page can send them, the Settings menu's own test
  const counts = countsOffered();
  return (
    <section
      aria-labelledby="ngfxe-privacy-h"
      data-privacy={place}
      className="flex items-start gap-2.5 rounded-lg border bg-card px-4 py-2.5"
    >
      {/* the shield centred on the first line, not making it taller */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
        <ShieldCheckIcon className="size-icon-sm text-muted-foreground" />
      </span>
      {/* its words held to a reading measure on a wide window, no word alone on their last line */}
      <p className="max-w-prose min-w-0 flex-1 text-left text-body text-pretty text-muted-foreground">
        <SectionLabel asChild>
          <span id="ngfxe-privacy-h" className="mr-2">
            {PRIVACY_TITLE}
          </span>
        </SectionLabel>
        {shortNotice(place, counts)}
      </p>
    </section>
  );
}

/** The notice as a quiet card, in a browser. */
export function PrivacyNotice() {
  const place = privacyPlace();
  return place === "desktop" ? null : <BrowserNotice place={place} />;
}
