// SPDX-License-Identifier: MPL-2.0
// The × at the end of a row in the card beside the phone (`QueueRow.tsx`): `tip` is what it does (Cancel, Remove).

import { XIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

export function RowX({
  tip,
  name,
  onClick,
  ...data
}: {
  tip: string;
  name: string;
  onClick: () => void;
  [data: `data-${string}`]: string;
}) {
  return (
    <Tip tip={tip}>
      <Button variant="ghost" size="icon-xs" aria-label={`${tip} ${name}`} onClick={onClick} {...data}>
        <XIcon />
      </Button>
    </Tip>
  );
}
