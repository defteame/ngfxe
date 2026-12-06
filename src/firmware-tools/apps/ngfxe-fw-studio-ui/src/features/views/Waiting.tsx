// SPDX-License-Identifier: MPL-2.0
// A fact still being read: its line, and the spinner.

import { Spinner } from "@ngfxe/ui-kit/components/form";

export function Waiting({ text }: { text: string }) {
  return (
    <div className="flex items-center gap-2 text-body text-muted-foreground">
      <Spinner /> {text}
    </div>
  );
}
