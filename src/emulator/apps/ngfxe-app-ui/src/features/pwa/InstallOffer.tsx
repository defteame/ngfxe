// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (`../../model/pwa/offer.ts` says when): a quiet card among Home's notes on a
// phone or tablet, so it lies over nothing. *Install ngfxe* with the browser's own question behind its button where the
// browser gives one (Android's Chrome); on iOS Safari, which asks nothing, the way to it (Share, then Add to Home
// Screen). *Not now* dismisses it for good in this browser.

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
    iosSafari: state.iosSafari,
    prompt: state.question !== null,
    dismissed: state.dismissed,
    ran: state.ran,
  });
  if (offer === null) return null;
  return (
    <aside
      aria-label={offer === "ios" ? OFFER_WORDS.iosTitle : OFFER_WORDS.title}
      data-install-offer={offer}
      className="flex items-start gap-3 rounded-lg border bg-card p-3"
    >
      <img src="./icon-192.png" alt="" className="size-control shrink-0 rounded-md" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <strong className="font-heading text-section-title font-semibold">
          {offer === "ios" ? OFFER_WORDS.iosTitle : OFFER_WORDS.title}
        </strong>
        {offer === "ios" ? (
          <p className="text-body text-muted-foreground">
            {OFFER_WORDS.iosBefore}{" "}
            <ShareIcon
              aria-label={OFFER_WORDS.iosShare}
              className="inline size-icon-sm align-text-bottom text-primary"
            />
            {OFFER_WORDS.iosAfter}
          </p>
        ) : (
          <>
            <p className="text-body text-muted-foreground">{OFFER_WORDS.banner}</p>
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
          </>
        )}
      </div>
      <Button variant="ghost" size="icon-sm" aria-label={OFFER_WORDS.dismiss} onClick={dismissOffer}>
        <XIcon />
      </Button>
    </aside>
  );
}
