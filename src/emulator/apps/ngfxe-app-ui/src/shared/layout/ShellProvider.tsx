// SPDX-License-Identifier: MPL-2.0
// The page's shell layout (`./shell.ts`'s `shellLayout`), kept current for the page from the kit's layout model, the
// window's size and the host. Every part of a shell reads it here (`useShellLayout`), so they all agree.
//
// A change of shell waits while the page is busy with its own parts (`shellBusy`: a menu, a drawer or a popover open,
// anchored in the shell, or a field with the keyboard, as when a window turns or a keyboard comes up), so the page does
// not change under what the person is doing. A modal dialog does not hold it: it stands over the page apart from the
// shell and stays as the shell behind it changes, so a window narrowed to a phone's width under one (Settings ›
// Storage…) shows the phone's shell behind it, as a page opened at that width does, never a desktop's top bar cut at
// the window's edge. What the bars hold and how the menu stands follow the window at once. Outside a provider (a part
// drawn alone, a test's) a part reads the page's own layout in a browser, with no wait.

import { createContext, useContext, useLayoutEffect, useMemo, useState, type ReactNode } from "react";

import { useLayout } from "@ngfxe/ui-kit/layout";
import { fieldHasKeyboard, overlayOpen } from "@ngfxe/ui-kit/overlay";

import { shellLayout, shellOf, type Host, type ShellLayout } from "./shell";
import { useWindowArea } from "./window";

/** How often a change of shell that waits looks again, milliseconds. */
const RETRY_MS = 400;

/** Whether a change of shell waits: an overlay of the page's own open (any but a modal dialog, which stands apart from
 *  the shell), or a field with the keyboard. */
function shellBusy(): boolean {
  return overlayOpen(["dialog"]) || fieldHasKeyboard();
}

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
      if (shellBusy()) {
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
