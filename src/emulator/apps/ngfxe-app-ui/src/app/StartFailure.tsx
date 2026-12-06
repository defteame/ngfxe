// SPDX-License-Identifier: MPL-2.0
// The emulator did not start: the page's one view then, in the starting view's card (./StartCard.tsx) — what happened,
// and the ways on: Reload, the demo, and HLE where LLE mode's module did not start. The advice to use a current browser
// only where the browser lacks what the core needs (its words open as `@ngfxe/core`'s `lackingWords` do).

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

import { StartCard } from "./StartCard";

/** The opening of the core's words for a browser that lacks what it needs (`@ngfxe/core`'s `lackingWords`). */
const LACKING = "This browser cannot";

export function StartFailure({ message, lle = false }: { message: string; lle?: boolean }) {
  return (
    <StartCard role="alert">
      <h1 className="font-heading text-title font-semibold tracking-tight">The emulator could not start</h1>
      <Callout variant="destructive">
        <span className="min-w-0 wrap-break-word">{message}</span>
      </Callout>
      {message.startsWith(LACKING) ? <p className="text-body text-muted-foreground">Use a current browser.</p> : null}
      <div className="grid gap-2 @sm/page:flex @sm/page:flex-wrap">
        <Button
          onClick={() => {
            window.location.reload();
          }}
        >
          Reload
        </Button>
        <Button variant="outline" asChild>
          <a href="?core=demo">Open the demo</a>
        </Button>
        {lle ? (
          <Button variant="outline" asChild>
            <a href="?dsp=hle">Try HLE instead</a>
          </Button>
        ) : null}
      </div>
    </StartCard>
  );
}
