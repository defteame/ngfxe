// SPDX-License-Identifier: MPL-2.0
// The page's shell layout (`./shell.ts`), kept current: the provider alone follows the window, and every part reads it
// here (`useShellLayout`), so they agree. A change of shell waits while the page is busy (`pageBusy`: an overlay open,
// or a field with the keyboard); where the facets and the panel stand follows the window at once.

import { type ReactNode, createContext, useContext, useEffect, useLayoutEffect, useMemo, useState } from "react";

import { useLayout } from "@ngfxe/ui-kit/layout";
import { pageBusy } from "@ngfxe/ui-kit/overlay";

import { type ShellLayout, shellLayout, shellOf } from "./shell.ts";

/** How often a change of shell that waits looks again, milliseconds. */
const RETRY_MS = 400;

const Given = createContext<ShellLayout | null>(null);

/** The window's layout width: the root's client box (a pinch-zoom leaves it as it is), else the window's. */
function layoutWidth(): number {
  const w = document.documentElement.clientWidth;
  return w > 0 ? w : window.innerWidth;
}

function useWindowWidth(): number {
  const [width, setWidth] = useState(layoutWidth);
  useEffect(() => {
    const update = () => setWidth(layoutWidth());
    update();
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);
  return width;
}

export function ShellProvider({ children }: { children: ReactNode }): ReactNode {
  const layout = useLayout();
  const width = useWindowWidth();
  const wanted = shellOf(layout);
  const [kept, setKept] = useState(wanted);
  useLayoutEffect(() => {
    if (kept === wanted) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const settle = () => {
      if (pageBusy()) timer = setTimeout(settle, RETRY_MS);
      else setKept(wanted);
    };
    settle();
    return () => clearTimeout(timer);
  }, [kept, wanted]);
  const value = useMemo(() => shellLayout(layout, width, kept), [layout, width, kept]);
  return <Given value={value}>{children}</Given>;
}

/** The page's shell layout (`./shell.ts`). */
export function useShellLayout(): ShellLayout {
  const given = useContext(Given);
  if (given === null) throw new Error("no ShellProvider above");
  return given;
}
