// SPDX-License-Identifier: MPL-2.0
// How a phone is made from a flash image, the same everywhere (a registry image's row, an image file's, a build's end):
// one outline Start, opening the new phone's dialog (`./NewPhoneDialog.tsx`). One phone is made at a time; while one is
// being made, Start waits.

import { PlayIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { useApp, useAppStore } from "../../store/context";

/** Start for flash image `image` (`label`: its row's name, for screen readers). */
export function NewPhoneActions({ image, label }: { image: string; label: string }) {
  const store = useAppStore();
  const making = useApp((s) => s.flow.busy && !s.flow.configuring);
  const act = store.getState;
  return (
    <Button
      variant="outline"
      size="sm"
      aria-label={`Start a new phone instance from ${label}`}
      disabled={making}
      data-start-new=""
      onClick={() => {
        act().configureNew(image);
      }}
    >
      <PlayIcon /> Start
    </Button>
  );
}
