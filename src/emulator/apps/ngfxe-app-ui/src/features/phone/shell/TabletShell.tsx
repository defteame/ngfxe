// SPDX-License-Identifier: MPL-2.0
// The tablet's shell of the running phone (`docs/architecture/ui.md`, the shells), for a window larger than a phone's
// under a finger alone: the desktop's (`./DesktopShell.tsx`) with its top bar's menus as the kit's finger sheets and
// Stop labelled.

import { DesktopShell } from "./DesktopShell";
import type { ShellProps } from "./shellProps";

export function TabletShell(props: ShellProps) {
  return <DesktopShell {...props} tablet />;
}
