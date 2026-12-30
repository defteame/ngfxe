// SPDX-License-Identifier: MPL-2.0
// The landing page's downloads: a button in two parts and the list behind it, both made from `targets.downloads`
// (`release.ts`). The wide part downloads for the device the page is open on, which the stylesheet tells apart
// (`styles.css`'s `android`), so each device's link is in the page and one is shown. The narrow part, at its end, opens
// the list of every download: the browser's own popover, since the page has no script, placed at the button by the
// stylesheet (`.landing-downloads`). It looks as the kit's menus do and is a list of links: Tab goes through it, Escape
// closes it.

import { ChevronDownIcon, PackageIcon, SmartphoneIcon } from "lucide-react";
import type { ComponentType, ReactNode, SVGProps } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { MENU_ITEM, MENU_ITEM_TONE, MENU_SURFACE } from "@ngfxe/ui-kit/components/menu-row";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Download } from "./release";
import type { Targets } from "./targets";
import { WORDS } from "./words";

/** The list's id, which the button's narrow part opens. */
const LIST = "ngfxe-downloads";

/** Windows' sign: a window of four panes, in the text's colour. */
function WindowsIcon(props: SVGProps<SVGSVGElement>) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M3 3h8.5v8.5H3zM12.5 3H21v8.5h-8.5zM3 12.5h8.5V21H3zM12.5 12.5H21V21h-8.5z" />
    </svg>
  );
}

/** Each system's sign. */
const SIGNS: Record<Download["id"], ComponentType<SVGProps<SVGSVGElement>>> = {
  windows: WindowsIcon,
  android: SmartphoneIcon,
};

/** Shown on an Android device alone, or everywhere else. */
const SHOWN = { android: "hidden android:inline-flex", other: "android:hidden" };

/** A row of the list: a menu's row that is a link. */
function Row({ href, link, children }: { href: string; link: string; children: ReactNode }) {
  return (
    <a
      href={href}
      data-link={link}
      className={cn(
        MENU_ITEM,
        MENU_ITEM_TONE.default,
        "cursor-pointer hover:bg-hover hover:text-hover-foreground pressed:overlay-pressed",
      )}
    >
      {children}
    </a>
  );
}

/** The button and its list; `note`, the id of the line that says more of the desktop app. */
export function Downloads({ targets, note }: { targets: Targets; note: string }) {
  return (
    <div className="landing-download flex w-full rounded-md bg-background">
      {targets.downloads.map(({ id, href, on }) => {
        const Sign = SIGNS[id];
        return on === undefined ? null : (
          <Button key={id} asChild variant="outline" split="action" className={cn("min-w-0 flex-1", SHOWN[on])}>
            <a href={href} data-link={id} aria-describedby={on === "other" ? note : undefined}>
              <Sign aria-hidden="true" className="landing-ways-sign" />
              {WORDS.downloads[id].get}
            </a>
          </Button>
        );
      })}
      <Button variant="outline" size="icon" split="menu" aria-label={WORDS.chooseDownload} popoverTarget={LIST}>
        <ChevronDownIcon aria-hidden="true" />
      </Button>
      <div
        id={LIST}
        popover="auto"
        role="group"
        aria-label={WORDS.downloadList}
        className={cn(
          MENU_SURFACE,
          "landing-downloads animate-in text-left duration-(--dur) ease-out fade-in-0 zoom-in-98",
        )}
      >
        <ul>
          {targets.downloads.map(({ id, href }) => {
            const Sign = SIGNS[id];
            return (
              <li key={id}>
                <Row href={href} link={`list-${id}`}>
                  <Sign aria-hidden="true" />
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span>{WORDS.downloads[id].name}</span>
                    <span data-slot="menu-item-note" className="text-note text-muted-foreground">
                      {WORDS.downloads[id].note}
                    </span>
                  </span>
                </Row>
              </li>
            );
          })}
          {/* the kit's separator, drawn as the last row's own line: nothing between two rows for a screen reader */}
          <li className="-mx-1 mt-1 border-t border-border px-1 pt-1">
            <Row href={targets.allDownloads} link="list-all">
              <PackageIcon aria-hidden="true" />
              <span className="min-w-0 flex-1">{WORDS.allDownloads}</span>
            </Row>
          </li>
        </ul>
      </div>
    </div>
  );
}
