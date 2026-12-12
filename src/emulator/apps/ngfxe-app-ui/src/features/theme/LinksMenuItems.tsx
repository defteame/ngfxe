// SPDX-License-Identifier: MPL-2.0
// The project's links a top bar has no room for, in its Settings menu after a rule (`../chrome/HomeBar.tsx` says
// which): the quick guide, the landing site (same tab), the source on GitHub (a new tab) and *Try other emulators* (its
// dialog), named as a running phone's Help menu names them, so none is out of reach on a narrow window.

import { CircleHelpIcon, CodeIcon, GlobeIcon, UsersIcon } from "lucide-react";

import { REPOSITORY } from "@ngfxe/brand/project";
import { MenuItem, MenuSeparator } from "@ngfxe/ui-kit/components/menu";

import { EMULATORS_WORDS } from "../../model/emulators/words";
import { GUIDE_TITLE } from "../../model/guide/quickGuide";
import { useAppStore } from "../../store/context";

/** The links away from the bar: Guide; the website's address (none: not away, or the page has no site); the source;
 *  *Try other emulators*. */
export interface AwayLinks {
  readonly guide: boolean;
  readonly site: string | null;
  readonly source: boolean;
  readonly emulators: boolean;
}

export function LinksMenuItems({ away }: { away: AwayLinks }) {
  const store = useAppStore();
  const { guide, site, source, emulators } = away;
  if (!guide && site === null && !source && !emulators) return null;
  return (
    <>
      <MenuSeparator />
      {guide ? (
        <MenuItem
          item="guide"
          onSelect={() => {
            store.getState().openDialog("guide");
          }}
        >
          <CircleHelpIcon /> {GUIDE_TITLE}
        </MenuItem>
      ) : null}
      {site === null ? null : (
        <MenuItem
          item="site"
          onSelect={() => {
            window.location.assign(site);
          }}
        >
          <GlobeIcon /> Website
        </MenuItem>
      )}
      {source ? (
        <MenuItem
          item="source"
          onSelect={() => {
            window.open(REPOSITORY, "_blank", "noopener,noreferrer");
          }}
        >
          <CodeIcon /> GitHub
        </MenuItem>
      ) : null}
      {emulators ? (
        <MenuItem
          item="emulators"
          onSelect={() => {
            store.getState().openDialog("emulators");
          }}
        >
          <UsersIcon /> {EMULATORS_WORDS}
        </MenuItem>
      ) : null}
    </>
  );
}
