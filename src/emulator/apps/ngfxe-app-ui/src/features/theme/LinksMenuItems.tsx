// SPDX-License-Identifier: MPL-2.0
// The project's links a top bar has no room for, in its Settings menu after a rule (`../chrome/HomeBar.tsx` says
// which): the quick guide, *Credits and notices*, the landing site (same tab), the source on GitHub (a new tab) and
// *Try other projects* (its dialog), each its words alone as in the bar, named as a running phone's Help menu names
// them, so none is out of reach on a narrow window; and in a browser on Android, whatever the bar's width, the Android
// app's download, which the bar never holds.

import { ANDROID_DOWNLOAD, REPOSITORY } from "@ngfxe/brand/project";
import { MenuItem, MenuSeparator } from "@ngfxe/ui-kit/components/menu";

import { CREDITS_TITLE } from "../../model/credits/words";
import { EMULATORS_WORDS } from "../../model/emulators/words";
import { GUIDE_TITLE } from "../../model/guide/quickGuide";
import { ANDROID_WORDS } from "../../model/pwa/offer";
import { useAppStore } from "../../store/context";

/** The links away from the bar: the Android app (in a browser on Android); Guide; Credits; the website's address (none:
 *  not away, or the page has no site); the source; *Try other projects*. */
export interface AwayLinks {
  readonly android?: boolean;
  readonly guide: boolean;
  readonly credits: boolean;
  readonly site: string | null;
  readonly source: boolean;
  readonly emulators: boolean;
}

export function LinksMenuItems({ away }: { away: AwayLinks }) {
  const store = useAppStore();
  const { android = false, guide, credits, site, source, emulators } = away;
  if (!android && !guide && !credits && site === null && !source && !emulators) return null;
  return (
    <>
      <MenuSeparator />
      {android ? (
        <MenuItem
          item="android"
          onSelect={() => {
            window.open(ANDROID_DOWNLOAD, "_blank", "noopener,noreferrer");
          }}
        >
          {ANDROID_WORDS}
        </MenuItem>
      ) : null}
      {guide ? (
        <MenuItem
          item="guide"
          onSelect={() => {
            store.getState().openDialog("guide");
          }}
        >
          {GUIDE_TITLE}
        </MenuItem>
      ) : null}
      {credits ? (
        <MenuItem
          item="credits"
          onSelect={() => {
            store.getState().openDialog("credits");
          }}
        >
          {CREDITS_TITLE}
        </MenuItem>
      ) : null}
      {site === null ? null : (
        <MenuItem
          item="site"
          onSelect={() => {
            window.location.assign(site);
          }}
        >
          Website
        </MenuItem>
      )}
      {source ? (
        <MenuItem
          item="source"
          onSelect={() => {
            window.open(REPOSITORY, "_blank", "noopener,noreferrer");
          }}
        >
          GitHub
        </MenuItem>
      ) : null}
      {emulators ? (
        <MenuItem
          item="emulators"
          onSelect={() => {
            store.getState().openDialog("emulators");
          }}
        >
          {EMULATORS_WORDS}
        </MenuItem>
      ) : null}
    </>
  );
}
