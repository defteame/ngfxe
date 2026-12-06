// SPDX-License-Identifier: MPL-2.0
// Not kept, while the running phone's state is not being kept (its keep did not open: the status's `not_kept`): never
// hidden while it lasts; its title says why and what keeps a moment all the same, and so does a tap (a notice).

import { cn } from "@ngfxe/ui-kit/utils";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Badge } from "@ngfxe/ui-kit/components/badge";

import { useAppStore } from "../../../store/context";

/** What keeps a moment while the state is not kept: a snapshot, which comes as a download too. */
const KEEP_A_MOMENT = "Save a snapshot to download this moment.";

/** The phone's state not kept (`why`: the storage's words): a mark on the bar while it lasts. Its title says why and
 *  what keeps a moment; tapped or clicked, a notice says the same (a finger has no title). */
export function NotKeptMark({ why }: { why: string }) {
  const store = useAppStore();
  if (why === "") return null;
  const words = `This phone's state isn't kept (${why}). ${KEEP_A_MOMENT}`;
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
        Not kept
      </button>
    </Badge>
  );
}
