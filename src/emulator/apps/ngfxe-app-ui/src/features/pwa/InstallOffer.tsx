// SPDX-License-Identifier: MPL-2.0
// The offer to install ngfxe (`../../model/pwa/offer.ts` says when): a quiet card among Home's notes on a phone or
// tablet, so it lies over nothing. It says why, then how. On Android two ways, one under the other, each with what one
// gets: the Android app's download, then the page on the Home Screen, with the browser's own question behind its button
// or the way in Firefox's menu (`./AndroidWays.tsx`). Elsewhere *Install ngfxe* with the browser's question where it
// gives one; on iOS, which asks nothing, the way to it in this browser (Share, then Add to Home Screen). *Not now*, the
// × of each, dismisses it for good in this browser, on Android both ways.

import { ShareIcon, XIcon } from "lucide-react";
import { useStore } from "zustand";

import { Button } from "@ngfxe/ui-kit/components/button";

import { askToInstall, dismissOffer, installStore } from "../../store/install";
import { isEarly } from "../../model/library/families";
import { OFFER_WORDS, offerOf } from "../../model/pwa/offer";
import { host } from "../../core/env";
import { AndroidWays } from "./AndroidWays";

/** The offer on Home; `product`: on that model's page, where it is Android's card alone, without the app where the app
 *  doesn't run the model. */
export function InstallOffer({ product }: { product?: string }) {
  const state = useStore(installStore);
  const apart = product !== undefined && isEarly(product);
  const offer = offerOf({
    app: host() !== "browser",
    installed: state.installed,
    touch: state.touch,
    ios: state.ios,
    android: state.android,
    prompt: state.question !== null,
    settled: state.settled,
    dismissed: state.dismissed,
    refused: state.refused,
    apart,
    ran: state.ran,
  });
  if (offer === null || (product !== undefined && offer !== "android")) return null;
  const app = offer === "android" && !apart;
  const dismiss = () => {
    dismissOffer(app);
  };
  const title = offer === "ios" ? OFFER_WORDS.iosTitle : OFFER_WORDS.title;
  return (
    <aside
      aria-label={title}
      data-install-offer={offer}
      className="flex items-start gap-2.5 rounded-lg border bg-card p-4 text-body"
    >
      {/* the app's own sign centred on the title's line, its words on the next cards' edge; not on the narrowest page,
          where the title needs the room to keep its one line */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center @max-[21rem]/page:hidden">
        <img src="./icon-192.png" alt="" className="size-icon-sm rounded-sm" />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-3 text-pretty">
        {/* the × centred on the title's line, not making it taller, as the next cards' is */}
        <div className="flex items-start">
          <strong className="min-w-0 flex-1 font-heading font-semibold">{title}</strong>
          <span className="flex h-(--text-body--line-height) shrink-0 items-center">
            <Button variant="ghost" size="icon-xs" pull="mark" aria-label={OFFER_WORDS.dismiss} onClick={dismiss}>
              <XIcon />
            </Button>
          </span>
        </div>
        {offer === "android" ? (
          <AndroidWays app={app} />
        ) : (
          <div className="flex flex-col gap-1 text-muted-foreground">
            <p>{OFFER_WORDS.why}</p>
            {offer === "ios" && state.ios !== null ? (
              <p>
                {OFFER_WORDS.iosBefore}{" "}
                <ShareIcon
                  role="img"
                  aria-label={OFFER_WORDS.iosShare}
                  className="inline size-icon-sm align-text-bottom text-primary"
                />
                {OFFER_WORDS.iosAfter[state.ios]}
              </p>
            ) : null}
          </div>
        )}
        {offer === "banner" ? (
          <div className="flex gap-2">
            <Button
              size="sm"
              onClick={() => {
                void askToInstall();
              }}
            >
              {OFFER_WORDS.install}
            </Button>
            <Button size="sm" variant="ghost" onClick={dismiss}>
              {OFFER_WORDS.dismiss}
            </Button>
          </div>
        ) : null}
      </div>
    </aside>
  );
}
