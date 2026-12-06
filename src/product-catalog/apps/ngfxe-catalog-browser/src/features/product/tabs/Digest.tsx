// SPDX-License-Identifier: MPL-2.0
// A SHA-256 shortened to its first twelve characters, the whole of it copied by its button.

import type { ReactNode } from "react";

import { CopyButton } from "../../../shared/ui/CopyButton.tsx";

export function Digest({ value }: { value: string }): ReactNode {
  return (
    <span className="inline-flex items-center gap-0.5 font-mono text-note text-muted-foreground">
      {value.slice(0, 12)}…
      <CopyButton text={value} label="Copy the whole digest" />
    </span>
  );
}
