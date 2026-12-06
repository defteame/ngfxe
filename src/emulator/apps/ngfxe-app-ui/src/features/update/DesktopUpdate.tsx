// SPDX-License-Identifier: MPL-2.0
// The desktop app's update notice (the kit's `update`, shared with the studio): a newer ngfxe offered, its download,
// the restart, a failure and why, and the update said once after, in a corner of the window on Home and over a running
// phone. A restart while a phone runs stops it first, as closing the window does, its state kept. Nothing in a browser.

import { NGFXE, UpdateNotice } from "@ngfxe/brand/update";

import { useApp } from "../../store/context";
import { askUpdate, useUpdates } from "./useUpdates";

/** What a restart also does while a phone runs. */
const RESTART_STOPS = "The running phone is stopped first, its state kept.";

export function DesktopUpdate() {
  const status = useUpdates();
  const running = useApp((s) => s.phone !== null);
  // above the status bar (2rem), as far from it as from the window's side
  return (
    <UpdateNotice
      status={status}
      name={NGFXE}
      onAsk={askUpdate}
      note={running ? RESTART_STOPS : null}
      className="bottom-12"
    />
  );
}
