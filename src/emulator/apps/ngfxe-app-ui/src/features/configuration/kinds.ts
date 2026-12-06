// SPDX-License-Identifier: MPL-2.0
// The form's mode (new, stopped, running) and which rows carry a caption there. Only the exception is marked: "Can't
// change later" on a new phone's row fixed once made, "On restart" on a running phone's row that waits for a restart,
// "Waiting for restart" on a change that waits. Nothing applied at once is marked.

import type { ConfigItem } from "../../core/types";

export type ConfigMode = "new" | "stopped" | "running";

/** A row's caption: fixed once made, applied on restart, or a change waiting for it. */
export type Mark = "fixed" | "restart" | "waiting";

export const MARK_WORDS: Record<Mark, string> = {
  fixed: "Can't change later",
  restart: "On restart",
  waiting: "Waiting for restart",
};

/** The caption a `kind` row shows in `mode` (`waiting`: its change waits for the restart), or none. */
export function markShown(kind: ConfigItem["kind"], mode: ConfigMode, waiting = false): Mark | null {
  switch (mode) {
    case "new":
      return kind === "fixed" ? "fixed" : null;
    case "stopped":
      return null;
    case "running":
      return waiting ? "waiting" : kind === "on_restart" ? "restart" : null;
  }
}
