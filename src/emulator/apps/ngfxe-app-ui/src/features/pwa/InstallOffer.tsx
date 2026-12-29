// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (`../../model/pwa/offer.ts` says when): a quiet card among Home's notes on a
// phone or tablet, so it lies over nothing. It says why, then how: *Install ngfxe* with the browser's own question
// behind its button where the browser gives one (Android's Chrome); on iOS, which asks nothing, the way to it in this
// browser (Share, then Add to Home Screen). *Not now* dismisses it for good in this browser.

import { ShareIcon, XIcon } from "lucide-react";
import { useStore } from "zustand";

import { Button } from "@ngfxe/ui-kit/components/button";

import { askToInstall, dismissOffer, installStore } from "../../store/install";
import { OFFER_WORDS, offerOf } from "../../model/pwa/offer";
import { inDesktop } from "../../core/env";

export function InstallOffer() {
  const state = useStore(installStore);
  const offer = offerOf({
    desktop: inDesktop(),
    installed: state.installed,
    touch: state.touch,
    ios: state.ios,
    prompt: state.question !== null,
    dismissed: state.dismissed,
    ran: state.ran,
  });
  if (offer === null) return null;
  const title = offer === "ios" ? OFFER_WORDS.iosTitle : OFFER_WORDS.title;
  return (
    <aside
      aria-label={title}
      data-install-offer={offer}
      className="flex items-start gap-2.5 rounded-lg border bg-card px-4 py-2.5 text-body"
    >
      {/* the app's own sign centred on the title's line, its words on the next cards' edge; not on the narrowest page,
          where the title needs the room to keep its one line */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center @max-[21rem]/page:hidden">
        <img src="./icon-192.png" alt="" className="size-icon-sm rounded-sm" />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1.5 text-pretty">
        {/* the × centred on the title's line, not making it taller, as the next cards' is */}
        <div className="flex items-start">
          <strong className="min-w-0 flex-1 font-heading font-semibold">{title}</strong>
          <span className="flex h-(--text-body--line-height) shrink-0 items-center">
            <Button variant="ghost" size="icon-xs" aria-label={OFFER_WORDS.dismiss} onClick={dismissOffer}>
              <XIcon />
            </Button>
          </span>
        </div>
        <p className="text-muted-foreground">{OFFER_WORDS.why}</p>
        {offer === "ios" && state.ios !== null ? (
          <p className="text-muted-foreground">
            {OFFER_WORDS.iosBefore}{" "}
            <ShareIcon
              role="img"
              aria-label={OFFER_WORDS.iosShare}
              className="inline size-icon-sm align-text-bottom text-primary"
            />
            {OFFER_WORDS.iosAfter[state.ios]}
          </p>
        ) : (
          <div className="mt-1 flex gap-2">
            <Button
              size="sm"
              onClick={() => {
                void askToInstall();
              }}
            >
              {OFFER_WORDS.install}
            </Button>
            <Button size="sm" variant="ghost" onClick={dismissOffer}>
              {OFFER_WORDS.dismiss}
            </Button>
          </div>
        )}
      </div>
    </aside>
  );
}
