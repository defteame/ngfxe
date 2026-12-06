// SPDX-License-Identifier: MPL-2.0
// What the kit's palette hint reads in the app's top bars: whether the palette is open, how to open it, and its key
// shown only where a keyboard is likely.

import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../store/context";

export function usePaletteHint(): { open: boolean; onOpen: () => void; showKeys: boolean } {
  const store = useAppStore();
  const open = useApp((s) => s.palette);
  const { fingerOnly } = useShellLayout();
  return {
    open,
    onOpen: () => {
      store.getState().setPalette(true);
    },
    showKeys: !fingerOnly,
  };
}
