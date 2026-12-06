// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (`../../model/pwa/offer.ts` says when): a quiet card at Home's foot on a
// phone or tablet, above the status bar and clear of the safe areas. *Install ngfxe* with the browser's own question
// behind its button where the browser gives one (Android's Chrome); on iOS Safari, which asks nothing, the way to it
// (Share, then Add to Home Screen). Never over a running phone; *Not now* dismisses it for good in this browser. It
// notes that a phone has run here (the offer waits for that), and where it stands, for Home's scroller to leave room
// (`../home/offerRoom.ts`).

import { ShareIcon, XIcon } from "lucide-react";
import { useEffect } from "react";
import { useStore } from "zustand";

import { Button } from "@ngfxe/ui-kit/components/button";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";

import { useApp } from "../../store/context";
import { askToInstall, dismissOffer, installStore, notePhoneRan } from "../../store/install";
import { OFFER_WORDS, offerOf } from "../../model/pwa/offer";
import { inDesktop } from "../../core/env";

/** The offer's card told to the store as it comes and goes. */
function placed(el: HTMLElement | null): void {
  installStore.setState({ offerBox: el });
}

export function InstallOffer() {
  const running = useApp((s) => s.phone !== null);
  const home = useApp((s) => s.phone === null && s.tryIt === null && s.route === "home");
  const state = useStore(installStore);
  useEffect(() => {
    if (running) notePhoneRan();
  }, [running]);
  const offer = offerOf({
    desktop: inDesktop(),
    installed: state.installed,
    touch: state.touch,
    iosSafari: state.iosSafari,
    prompt: state.question !== null,
    dismissed: state.dismissed,
    ran: state.ran,
    home,
  });
  if (offer === null) return null;
  return (
    <aside
      ref={placed}
      aria-label={offer === "ios" ? OFFER_WORDS.iosTitle : OFFER_WORDS.title}
      data-install-offer={offer}
      // above Home's status bar (32 px, and the home bar's safe area), clear of the side ones (a notch)
      className={cn(
        FLOATING,
        "fixed right-[max(0.75rem,env(safe-area-inset-right,0px))] bottom-[calc(2.75rem+env(safe-area-inset-bottom,0px))] left-[max(0.75rem,env(safe-area-inset-left,0px))] z-50 mx-auto flex max-w-md items-start gap-3 p-3",
      )}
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
