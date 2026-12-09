// SPDX-License-Identifier: MPL-2.0
// A filter that adds a kind to a list, with how many there are; none where there is none.

import { Button } from "@ngfxe/ui-kit/components/button";

export function Chip({
  words,
  count,
  on,
  onChange,
}: {
  words: string;
  count: number;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  if (count === 0) return null;
  return (
    <Button
      size="sm"
      variant={on ? "secondary" : "ghost"}
      aria-pressed={on}
      onClick={() => {
        onChange(!on);
      }}
    >
      {words} <span className="text-muted-foreground tabular-nums">{count}</span>
    </Button>
  );
}
