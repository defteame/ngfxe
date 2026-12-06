// SPDX-License-Identifier: MPL-2.0
// A button that copies a text: its icon and its name turn to Copied for a moment.

import { CheckIcon, CopyIcon } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

/** Copies a text (a folder's path, a digest); `label` names what it copies. */
export function CopyButton({ text, label = "Copy" }: { text: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(t);
  }, [copied]);
  const name = copied ? "Copied" : label;
  return (
    <Tip tip={name}>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={name}
        data-copy=""
        onClick={() => {
          void navigator.clipboard.writeText(text).then(
            () => setCopied(true),
            () => setCopied(false),
          );
        }}
      >
        {copied ? <CheckIcon aria-hidden="true" /> : <CopyIcon aria-hidden="true" />}
        <span className="sr-only" aria-live="polite">
          {copied ? "Copied" : ""}
        </span>
      </Button>
    </Tip>
  );
}
