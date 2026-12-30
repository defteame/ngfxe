// SPDX-License-Identifier: MPL-2.0
// The two ways to install ngfxe on Android, in the offer's card (`./InstallOffer.tsx`): the Android app (its download,
// and how many of the page's phones it runs, by the page's own table), then the page on the Home Screen, with the
// browser's install question behind its button or, in Firefox, the way in its menu; none where the browser has no way
// the page knows of (`homeWay`). A row each, a line between them: at the left its name over what one gets, at the right
// its button, centred on them; the buttons all one width, one that stands alone too (`BUTTON`).

import type { ReactNode } from "react";
import { useStore } from "zustand";

import { ANDROID_DOWNLOAD } from "@ngfxe/brand/project";
import { Button } from "@ngfxe/ui-kit/components/button";
import { cn } from "@ngfxe/ui-kit/utils";

import { inAndroid } from "../../model/library/families";
import { OFFER_WORDS, appSays, homeWay } from "../../model/pwa/offer";
import { useApp } from "../../store/context";
import { askToInstall, installStore, offerUsed } from "../../store/install";

/** A button's width: *Download*'s, so *Install* is as wide beside it and alone. */
const BUTTON = "w-full min-w-27";

/** One way: its name, what one gets, and its button (none: the words say how, as wide as the card). */
function Way({ way, name, action, children }: { way: string; name: string; action?: ReactNode; children: ReactNode }) {
  return (
    <li
      data-install-way={way}
      className="col-span-2 grid grid-cols-subgrid items-center not-first:mt-3 not-first:border-t not-first:pt-3"
    >
      <div className={cn("flex min-w-0 flex-col gap-0.5", action === undefined && "col-span-2")}>
        <span className="font-medium">{name}</span>
        <p className="text-note text-balance text-muted-foreground">{children}</p>
      </div>
      {action}
    </li>
  );
}

/** `app`: with the Android app (not on the page of a model it doesn't run). */
export function AndroidWays({ app }: { app: boolean }) {
  const models = useApp((s) => s.support?.models ?? null);
  const home = useStore(installStore, (s) => homeWay({ android: s.android, prompt: s.question !== null }));
  return (
    <ul className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-3">
      {app ? (
        <Way
          way="app"
          name={OFFER_WORDS.app}
          action={
            <Button asChild className={BUTTON}>
              {/* the same tab: a download leaves the page where it is */}
              <a href={ANDROID_DOWNLOAD} onClick={offerUsed}>
                {OFFER_WORDS.appGet}
              </a>
            </Button>
          }
        >
          {appSays(models === null ? null : { runs: inAndroid(models), all: models.length })}
        </Way>
      ) : null}
      {home === null ? null : (
        <Way
          way="home"
          name={OFFER_WORDS.home}
          action={
            home === "question" ? (
              <Button
                variant={app ? "outline" : "default"}
                className={BUTTON}
                onClick={() => {
                  void askToInstall(app);
                }}
              >
                {OFFER_WORDS.install}
              </Button>
            ) : undefined
          }
        >
          {home === "firefox" ? OFFER_WORDS.firefox : OFFER_WORDS.homeWhy}
        </Way>
      )}
    </ul>
  );
}
