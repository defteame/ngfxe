// SPDX-License-Identifier: MPL-2.0
// What a list says that the filter of what came with the phone leaves empty, and the way to see what is there.

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";

import { ONLY_PREBUILT } from "../../model/files/words";
import type { Files } from "./useFiles";

export function OnlyPrebuilt({ f }: { f: Files }) {
  return (
    <Empty variant="row" data-files-none="hidden">
      <span className="min-w-0 flex-1">{ONLY_PREBUILT}</span>
      <Button
        variant="outline"
        size="sm"
        onClick={() => {
          f.showPrebuilt(true);
        }}
      >
        Show it
      </Button>
    </Empty>
  );
}
