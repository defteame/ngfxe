// SPDX-License-Identifier: MPL-2.0
// What a move to another page tells: the tab's title, said in a polite live region, and the focus on the page's title
// (its `h2`) with the page at its top. A replace (a filter, a sort, typing) does none of this, so the caret stays where
// it is. The side panel moves the focus to its own heading (`features/panel`).

import { type ReactNode, useEffect, useRef, useState } from "react";

import type { Route } from "../model/routes.ts";
import { useCatalog } from "../store/context.tsx";
import { focusWhenDrawn } from "../shared/lib/focus.ts";
import type { Address } from "../shared/lib/router.ts";
import { APP_TITLE, pageKey, titleOf } from "./routes.ts";

export function Announcer({ route, address }: { route: Route; address: Address }): ReactNode {
  const lookups = useCatalog((s) => s.reading?.lookups ?? null);
  const title = titleOf(route, lookups);
  const [said, setSaid] = useState("");
  const last = useRef<{ n: number; page: string } | null>(null);
  useEffect(() => {
    document.title = `${title} · ${APP_TITLE}`;
  }, [title]);
  useEffect(() => {
    const now = { n: address.n, page: pageKey(route) };
    const before = last.current;
    if (before?.n === now.n) return;
    last.current = now;
    if (before === null || address.kind !== "push" || before.page === now.page) return;
    setSaid(title);
    // a page opened at an anchor scrolls there itself
    if (address.hash !== "") return;
    const main = document.querySelector("main");
    if (main !== null) main.scrollTop = 0;
    focusWhenDrawn("main [data-page-title]", { preventScroll: true });
  }, [address, route, title]);
  return (
    <div role="status" aria-live="polite" className="sr-only" data-testid="announced">
      {said}
    </div>
  );
}
