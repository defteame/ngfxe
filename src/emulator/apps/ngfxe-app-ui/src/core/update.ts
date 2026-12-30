// SPDX-License-Identifier: MPL-2.0
// The app's own updates (`@ngfxe/host-web/update`: the desktop shell's `ngfxe-update` or the Android library's) for the
// features above the core layer: this page's update store, null in a browser, whose page is always the site's newest.

import { createUpdates } from "@ngfxe/host-web/update";

export type { UpdateAsk, UpdateStatus, Updates } from "@ngfxe/host-web/update";

/** The page's update store (null in a browser). */
export const updates = createUpdates();
