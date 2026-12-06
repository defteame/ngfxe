// SPDX-License-Identifier: MPL-2.0
// A statement's source markers: a number links to the Sources tab's entry, `C` to the catalog's cell in the Facts tab.

import { Fragment, type MouseEvent, type ReactNode } from "react";

import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Marker, Phone } from "../../model/account.ts";
import { href } from "../../model/routes.ts";
import { useShellLayout } from "../../shared/layout/ShellProvider.tsx";
import { forBrowser, navigate } from "../../shared/lib/router.ts";
import { LINK, TIGHT_LINK } from "../../shared/ui/links.ts";

/** Shows what a marker names: its entry in the Sources tab, or the catalog's cell in the Facts tab. */
export type Cite = (marker: Marker) => void;

/** The id of the element a marker leads to: a web source by key, another source by number, a cell by name. */
export function anchorOf(m: Marker): string {
  if (m.kind === "catalog") return `cell-${m.target}`;
  return m.kind === "web" ? `source-${m.target}` : `source-${m.label}`;
}

/** A marker's URL (the tab and the entry), so it can be opened in a new browser tab or copied. */
export function markerHref(id: string, m: Marker): string {
  return href.product(id, m.kind === "catalog" ? "facts" : "sources", anchorOf(m));
}

/** A word joiner: the markers stay on their text's line, never alone at the start of the next. */
const JOIN = "\u2060";

/** A statement's source markers, superscript after its text: `¹,²`, `C`. An inherited statement's `C` names its
 *  model's cell (`from`) and leads to the model's page. Markers side by side keep the kit's narrow band; under a finger
 *  they are one target, a menu of their sources. */
export function Markers({
  source,
  phone,
  cite,
  from = null,
}: {
  source: string | undefined;
  phone: Phone;
  cite: Cite;
  from?: string | null;
}): ReactNode {
  const { finger } = useShellLayout();
  const markers = phone.citations.markers(source);
  if (markers.length === 0) return null;
  const theirs = (m: Marker) => from !== null && m.kind === "catalog";
  const go = (m: Marker) => {
    if (theirs(m) && from !== null) navigate(markerHref(from, m));
    else cite(m);
  };
  const follow = (e: MouseEvent<HTMLAnchorElement>, m: Marker) => {
    if (forBrowser(e)) return;
    e.preventDefault();
    go(m);
  };
  const words = (m: Marker) => `${m.words}${theirs(m) ? `, of ${from ?? ""}` : ""}`;
  if (finger && markers.length > 1) {
    const labels = markers.map((m) => m.label).join(",");
    return (
      <>
        {JOIN}
        <sup className="ml-0.5 text-micro font-medium whitespace-nowrap">
          <Menu>
            <MenuTrigger>
              <button
                type="button"
                data-markers={labels}
                aria-label={`sources ${labels}`}
                className={cn(LINK, "px-px pressed:bg-pressed")}
              >
                {labels}
              </button>
            </MenuTrigger>
            <MenuContent title="Sources">
              {markers.map((m) => (
                <MenuItem key={m.label} item={m.label} onSelect={() => go(m)}>
                  <span className="flex min-w-0 items-baseline gap-3">
                    <span className="w-5 shrink-0 text-muted-foreground tabular-nums">{m.label}</span>
                    <span className="min-w-0">{words(m)}</span>
                  </span>
                </MenuItem>
              ))}
            </MenuContent>
          </Menu>
        </sup>
      </>
    );
  }
  return (
    <>
      {JOIN}
      <sup className="ml-0.5 text-micro font-medium whitespace-nowrap">
        {markers.map((m, i) => (
          <Fragment key={m.label}>
            {i > 0 ? <span className="text-muted-foreground">,</span> : null}
            <a
              href={markerHref(theirs(m) && from !== null ? from : phone.id, m)}
              data-marker={m.label}
              title={theirs(m) ? `${m.words} (of ${from ?? ""})` : m.words}
              aria-label={`source ${m.label}: ${words(m)}`}
              onClick={(e) => follow(e, m)}
              className={cn(markers.length > 1 ? TIGHT_LINK : LINK, "px-px")}
            >
              {m.label}
            </a>
          </Fragment>
        ))}
      </sup>
    </>
  );
}
