// SPDX-License-Identifier: MPL-2.0
// The window commands: the core's shortcut names (`SHORTCUT_NAMES`, its key map's `[shortcuts.web]`), each a command of
// the kit's registry under that name, with what it does through the store's actions while a phone runs and whether it
// can now. A key runs one by its name (`../app/keyListeners.ts`, through the app's command service: the key map binds
// the key to the name), a menu's or the palette's item by the same name (the running phone's scope registers them:
// `../features/phone/registry/commands.ts`), and `runCommand` too: one path, whoever asks.

import type { Command } from "@ngfxe/ui-kit/registry";

import type { WindowCommand } from "../core/types";
import { powerKeyOf } from "../model/skin/keys";
import { MAX_SCALE } from "../model/skin/layout";
import { isLeast, stepped } from "../model/skin/size";
import type { AppState, PhoneSession } from "./state";

/** A window command, with the running phone. */
interface WindowCommandOf {
  id: WindowCommand;
  /** Whether it can run now (none: whenever a phone runs). */
  can?: (s: AppState, p: PhoneSession) => boolean;
  run: (s: AppState, p: PhoneSession) => void;
}

const OF_PHONE: readonly WindowCommandOf[] = [
  {
    id: "power",
    can: (_s, p) => powerKeyOf(p.face) !== null,
    run: (s) => {
      s.pressPower();
    },
  },
  { id: "pause", run: (s, p) => s.phoneCommand({ cmd: p.status.paused ? "resume" : "pause" }) },
  { id: "speed", run: (s, p) => s.phoneCommand({ cmd: "full_speed", on: !p.status.fast }) },
  // the network's commands in either DSP mode (LLE mode's radio is the DSP's own code)
  { id: "sms", run: (s) => s.openDialog("sms") },
  { id: "call", run: (s) => s.openDialog("call") },
  { id: "hangup", run: (s) => s.phoneCommand({ cmd: "hangup", from: "" }) },
  { id: "save", run: (s) => s.phoneCommand({ cmd: "save_snapshot" }) },
  { id: "load", run: (s) => s.pick("snapshot") },
  { id: "load-last", run: (s) => s.phoneCommand({ cmd: "load_snapshot" }) },
  { id: "screenshot", run: (s, p) => s.phoneCommand({ cmd: "screenshot", scale: p.scale }) },
  // the key map is the menu's Keyboard section
  { id: "keymap", run: (s) => s.setMenu(true, "keyboard") },
  { id: "keymap-reload", run: (s) => s.reloadKeymap() },
  {
    id: "zoom-in",
    can: (_s, p) => p.scale < MAX_SCALE,
    run: (s, p) => s.setScale(stepped(p.size, p.scale, p.measure, 1)),
  },
  {
    id: "zoom-out",
    can: (_s, p) => !isLeast(p.size, p.scale, p.measure),
    run: (s, p) => s.setScale(stepped(p.size, p.scale, p.measure, -1)),
  },
  { id: "zoom-fit", run: (s) => s.setScale("fit") },
  { id: "close", run: (s) => s.stop() },
];

/** The window commands as the registry takes them, read from the state: none can run while no phone does. */
export const WINDOW_COMMANDS: readonly Command<AppState>[] = OF_PHONE.map((w) => ({
  id: w.id,
  can: (s) => s.phone !== null && (w.can?.(s, s.phone) ?? true),
  run: (s) => {
    if (s.phone !== null) w.run(s, s.phone);
  },
}));

/** Runs the window command `c` where it can run now (`runCommand`'s). */
export function runWindowCommand(s: AppState, c: WindowCommand): void {
  const w = WINDOW_COMMANDS.find((x) => x.id === c);
  if (w !== undefined && w.can?.(s) !== false) w.run(s);
}
