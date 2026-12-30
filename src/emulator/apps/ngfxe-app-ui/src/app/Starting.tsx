// SPDX-License-Identifier: MPL-2.0
// The emulator starting: the page's view until the core answers, in the start's card (`./StartCard.tsx`). `silent`: the
// browser's database answers nothing, so the core may never start; what helps then is said in place of the wait.
//
// The Android app starts with ngfxe's wordmark in the middle of the screen, which Android draws before there is a page
// (`apps/ngfxe-android/res/drawable/wordmark.xml`, 6 dp a cell). There the page goes on with the same picture at the same
// place, and says under it that it starts.

import { Wordmark } from "@ngfxe/brand/wordmark";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { cn } from "@ngfxe/ui-kit/utils";

import { host } from "../core/env";
import { StorageSilent } from "../features/chrome/StorageSilent";
import { StartCard } from "./StartCard";
import styles from "./Starting.module.css";

const words = (
  <>
    <Spinner /> Starting the emulator…
  </>
);

export function Starting({ silent = false }: { silent?: boolean }) {
  if (host() === "android" && !silent)
    return (
      <div aria-busy="true" className="fixed inset-0 grid place-items-center bg-background" data-start-mark="">
        <div className="relative">
          <Wordmark className={cn(styles.mark)} />
          <span className="sr-only">ngfxe</span>
          <p className="absolute top-full left-1/2 mt-6 flex -translate-x-1/2 items-center gap-2 text-body whitespace-nowrap text-muted-foreground">
            {words}
          </p>
        </div>
      </div>
    );
  return (
    <StartCard aria-busy="true">
      {silent ? <StorageSilent /> : <p className="flex items-center gap-2 text-body text-muted-foreground">{words}</p>}
    </StartCard>
  );
}
