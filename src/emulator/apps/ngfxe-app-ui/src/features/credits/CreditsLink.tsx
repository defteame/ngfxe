// SPDX-License-Identifier: MPL-2.0
// The link to the music's credits beside wherever a built-in sound is named (the far end's and the microphone's rows,
// the call dialog): it opens Credits and licences (`./CreditsDialog.tsx`), a chunk of its own loaded on first open.

import { textLinkClass } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";

import { useAppStore } from "../../store/context";

/** A link that opens the credits: small words in the kit's text-link band (a finger's 44 px). */
export function CreditsLink({ children = "Credits" }: { children?: string }) {
  const store = useAppStore();
  return (
    <button
      type="button"
      className={cn(textLinkClass("action"), "text-note")}
      onClick={() => {
        store.getState().openDialog("credits");
      }}
    >
      {children}
    </button>
  );
}
