// SPDX-License-Identifier: MPL-2.0
// A window of the page whose script loads the first time it opens (`./chunk.ts`). Until it is there the page has no
// window yet, and says that one is coming (`windowComing`): a click leaves the keyboard at the button that asked for
// it, where the window gives it back as it closes, as it does from its second opening on.

import { Suspense, useLayoutEffect, type ReactNode } from "react";

import { chunk } from "./chunk";

/** How many windows were asked for and are still loading. */
let coming = 0;

/** Whether a window was asked for and is still loading. */
export function windowComing(): boolean {
  return coming > 0;
}

/** Stands in the window's place while it loads. */
function OnItsWay() {
  useLayoutEffect(() => {
    coming += 1;
    return () => {
      coming -= 1;
    };
  }, []);
  return null;
}

/** The window `load` brings. `asked`: false where it is only put on the page ahead of its first opening. */
export function lateWindow(load: () => Promise<() => ReactNode>) {
  const Window = chunk(load);
  return function LateWindow({ asked = true }: { asked?: boolean }) {
    return (
      <Suspense fallback={asked ? <OnItsWay /> : null}>
        <Window />
      </Suspense>
    );
  };
}
