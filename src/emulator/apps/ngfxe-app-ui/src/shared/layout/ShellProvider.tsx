// SPDX-License-Identifier: MPL-2.0
// The page's shell layout (`./shell.ts`'s `shellLayout`), kept current for the page from the kit's layout model, the
// window's size and the host. Every part of a shell reads it here (`useShellLayout`), so they all agree.
//
// A change of shell waits while the page is busy (`@ngfxe/ui-kit/overlay`'s `pageBusy`: an overlay open, or a field
// with the keyboard, as when a window turns or a keyboard comes up), so the page does not change under what the person
// is doing. What the bars hold and how the menu stands follow the window at once. Outside a provider (a part drawn
// alone, a test's) a part reads the page's own layout in a browser, with no wait.

import { createContext, useContext, useLayoutEffect, useMemo, useState, type ReactNode } from "react";

import { useLayout } from "@ngfxe/ui-kit/layout";
import { pageBusy } from "@ngfxe/ui-kit/overlay";

import { shellLayout, shellOf, type Host, type ShellLayout } from "./shell";
import { useWindowArea } from "./window";

/** How often a change of shell that waits looks again, milliseconds. */
const RETRY_MS = 400;

const Given = createContext<ShellLayout | null>(null);

/** The page's shell layout for its parts, in the host the page runs in (`host`). */
export function ShellProvider({ host, children }: { host: Host; children: ReactNode }) {
  const layout = useLayout();
  const size = useWindowArea();
  const wanted = shellOf(layout, host);
  const [kept, setKept] = useState(wanted);
  // the shell asked for is taken at once where nothing is busy (before the frame is drawn), else when nothing is
  useLayoutEffect(() => {
    if (kept === wanted) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const settle = () => {
      if (pageBusy()) {
        timer = setTimeout(settle, RETRY_MS);
        return;
      }
      setKept(wanted);
    };
    settle();
    return () => {
      clearTimeout(timer);
    };
  }, [kept, wanted]);
  const value = useMemo(() => shellLayout(layout, size, host, kept), [layout, size, host, kept]);
  return <Given value={value}>{children}</Given>;
}

/** The page as its shell lays it out. */
export function useShellLayout(): ShellLayout {
  const given = useContext(Given);
  const layout = useLayout();
  const size = useWindowArea(given === null);
  return useMemo(() => given ?? shellLayout(layout, size, "web"), [given, layout, size]);
}
