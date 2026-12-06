// SPDX-License-Identifier: MPL-2.0
// Whether the table's rows show their pictures: one line of words each, or a picture beside them.

import { ImageIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

export function TablePictures({ on, onChange }: { on: boolean; onChange: (on: boolean) => void }): ReactNode {
  return (
    <Button variant="outline" aria-pressed={on} onClick={() => onChange(!on)}>
      <ImageIcon aria-hidden="true" /> Pictures
    </Button>
  );
}
