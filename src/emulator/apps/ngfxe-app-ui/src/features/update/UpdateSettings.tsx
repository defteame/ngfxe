// SPDX-License-Identifier: MPL-2.0
// The app's update setting in the Settings menu: after a rule, *Update check* with what it does under it, and *Update to
// …* while one is out. In the Android app also *Check now* beside the version it has: a person who got the file from a
// page has no other place to look. Nothing in a browser.

import { DownloadIcon, RefreshCwIcon } from "lucide-react";

import { ANDROID, askOf, UPDATE_WORDS } from "@ngfxe/brand/update";
import { MenuCheckboxItem, MenuItem, MenuLabel, MenuSeparator } from "@ngfxe/ui-kit/components/menu";
import { notify } from "@ngfxe/ui-kit/components/sonner";

import { host } from "../../core/env";
import { useApp, useAppStore } from "../../store/context";
import { askUpdate, checkNow, useUpdates } from "./useUpdates";

/** The toast of what a check came to: the next one takes its place. */
const CHECKED_TOAST = "update-checked";

/** *Check now*: what it came to is said where the notice does not say it, on Home. */
function CheckNow({ current }: { current: string }) {
  const store = useAppStore();
  const check = async () => {
    const found = await checkNow();
    if (found === null || found.answer === "none") {
      notify.error(UPDATE_WORDS.noAnswer, { id: CHECKED_TOAST });
    } else if (found.phase.state !== "available") {
      notify.success(UPDATE_WORDS.newest(ANDROID, current), { id: CHECKED_TOAST });
    } else if (store.getState().phone !== null) {
      notify.info(UPDATE_WORDS.available(ANDROID, found.phase.version), {
        id: CHECKED_TOAST,
        description: UPDATE_WORDS.onceStopped,
      });
    } else notify.dismiss(CHECKED_TOAST);
  };
  return (
    <MenuItem
      data-update-now=""
      onSelect={() => {
        void check();
      }}
    >
      <RefreshCwIcon /> {UPDATE_WORDS.now}
      <span className="ml-auto text-note text-muted-foreground tabular-nums">{current}</span>
    </MenuItem>
  );
}

export function UpdateSettings() {
  const status = useUpdates();
  const running = useApp((s) => s.phone !== null);
  if (status?.current == null || status.phase.state === "off") return null;
  const p = status.phase;
  const android = host() === "android";
  return (
    <>
      <MenuSeparator />
      <MenuLabel>{UPDATE_WORDS.label}</MenuLabel>
      <MenuCheckboxItem
        checked={status.check}
        data-setting="updates"
        note={UPDATE_WORDS.settingNote}
        onSelect={() => {
          void askUpdate({ do: "check", on: !status.check });
        }}
      >
        {UPDATE_WORDS.setting}
      </MenuCheckboxItem>
      {android ? <CheckNow current={status.current} /> : null}
      {p.state === "available" && !(android && running) ? (
        <MenuItem
          data-update-menu=""
          onSelect={() => {
            void askUpdate(askOf(p.manual));
          }}
        >
          <DownloadIcon /> {UPDATE_WORDS.menuUpdate(p.version)}
        </MenuItem>
      ) : null}
    </>
  );
}
