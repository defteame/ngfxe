// SPDX-License-Identifier: MPL-2.0
// Not saved, while the running phone's state is not being kept (its keep did not open, or its writes are refused one after
// another: the status's `not_kept`): never
// hidden while it lasts; its title says why and what keeps a moment all the same, and so does a tap (a notice).

import { SaveOffIcon } from "lucide-react";

import { cn } from "@ngfxe/ui-kit/utils";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Badge } from "@ngfxe/ui-kit/components/badge";

import type { SteadyStatus } from "../../../model/status/pulse";
import { noRoom, unsavedOf, unsavedWords } from "../../../model/status/storageWords";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore } from "../../../store/context";

/** The phone's state not kept (`why`: the storage's words): a mark on the bar while it lasts. Its title says why and
 *  what keeps a moment; tapped or clicked, a notice says the same (a finger has no title). `words`: there
 *  is room for them, else its sign stands there. */
export function NotKeptMark({ status, words: worded = true }: { status: SteadyStatus; words?: boolean }) {
  const store = useAppStore();
  const downloads = useApp((s) => hostCan(s, "downloads"));
  const unsaved = unsavedOf(status, false);
  if (unsaved === null) return null;
  // what keeps a moment meanwhile: a snapshot, which a browser downloads too; room, where a snapshot finds none either;
  // nothing does once the files are gone
  const help = noRoom(unsaved)
    ? " Free some space, and it is saved again."
    : ` Save a snapshot to ${downloads ? "download" : "keep"} this moment.`;
  const words = unsavedWords(unsaved) + (unsaved.gone ? "" : help);
  return (
    <Badge variant="warning" size="note" bare className="shrink-0" role="status" title={words} data-not-kept="">
      <button
        type="button"
        className={cn(
          interactive({ focus: "inside", icon: "none", dim: false }),
          "inline-flex h-full cursor-pointer items-center gap-1.5 rounded-sm px-1.5 whitespace-nowrap hover:brightness-110",
        )}
        aria-label={words}
        onClick={() => {
          store.getState().say(words, true);
        }}
      >
        {worded ? "Not saved" : <SaveOffIcon aria-hidden="true" className="size-icon-xs" />}
      </button>
    </Badge>
  );
}
