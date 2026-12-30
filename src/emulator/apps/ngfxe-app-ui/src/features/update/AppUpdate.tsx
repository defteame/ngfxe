// SPDX-License-Identifier: MPL-2.0
// The app's update notice (the kit's `update`, shared with the studio), in a corner of the window: a newer ngfxe offered,
// its download, the restart, a failure and why, and the update said once after. Nothing in a browser.
//
// - The desktop app shows it on Home and over a running phone. A restart while a phone runs stops it first, as closing
//   the window does, its state kept.
// - The Android app's window is the phone's alone while one runs, and another version of ngfxe doesn't open the moment
//   a phone was left in: it starts again from what it saved. So the notice waits for Home, where no phone runs, and so
//   does *Update to …* in the Settings menu.

import { ANDROID, NGFXE, UpdateNotice } from "@ngfxe/brand/update";

import { host } from "../../core/env";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp } from "../../store/context";
import { askUpdate, useUpdates } from "./useUpdates";

/** What a restart also does while a phone runs. */
const RESTART_STOPS = "The running phone is stopped first, its state kept.";

/** Above the status bar (2rem), as far from it as from the window's side. */
const OVER_THE_BAR = "bottom-12";
/** On a phone's window, whose Home has no status bar: at its foot, as wide as Home's cards. */
const AT_THE_FOOT = "right-(--toast-inset) bottom-[calc(var(--toast-inset)+var(--safe-bottom))] w-auto";

export function AppUpdate() {
  const status = useUpdates();
  const running = useApp((s) => s.phone !== null);
  const { phoneWindow } = useShellLayout();
  const android = host() === "android";
  if (android && running) return null;
  return (
    <UpdateNotice
      status={status}
      name={android ? ANDROID : NGFXE}
      onAsk={askUpdate}
      note={running ? RESTART_STOPS : null}
      className={android && phoneWindow ? AT_THE_FOOT : OVER_THE_BAR}
    />
  );
}
