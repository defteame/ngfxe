// SPDX-License-Identifier: MPL-2.0
// A pre-built flash image's row in words: a download as it stands, and what Update does.

import { formatProgress, formatSize } from "@ngfxe/ui-kit/format";
import type { ImageTransfer } from "../../core/types";
import type { Where } from "./words";
import { type ReadyEntry } from "./readyMade";

/** A download as it stands, in words (`w`: where this host keeps it). */
export function transferText(t: ImageTransfer, w: Where): string {
  switch (t.kind) {
    case "running":
      return t.resumed > 0
        ? `${formatProgress(t.done, t.total)}, resumed at ${formatSize(t.resumed)}`
        : formatProgress(t.done, t.total);
    case "done":
      return w.onHere;
    case "failed":
      return `failed: ${t.why}`;
    case "cancelled":
      return "cancelled (a later download resumes it)";
  }
}

/** What Update does: the die replaced where it is kept, or the new one in its own revision's folder; a phone with its
 *  own memory runs on it, one that never ran starts from its image. */
export function updateWords(e: ReadyEntry): string {
  return e.fetch?.replace === true
    ? "Replaces it with the newer one; phone instances that ran keep their memory."
    : "Downloads the newer one; the older one stays.";
}

/** Where a row comes from, for its badge's tooltip: the first registry that offers it, then any other. */
export function registryWords(sources: readonly { name: string; host: string }[] | undefined): string | null {
  const [first, ...rest] = sources ?? [];
  if (first === undefined) return null;
  const also = rest.length === 0 ? "" : ` · also from ${rest.map((r) => r.name).join(", ")}`;
  return `From ${first.name}, ${first.host}${also}`;
}
