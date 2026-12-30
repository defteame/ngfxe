// SPDX-License-Identifier: MPL-2.0
// That changes of the running phone wait for a restart, in the page's one place for such words (`./NoteStrip.tsx`):
// "Restart to apply 2 changes", up to two of them named where the page is wide, with Discard and Restart now (the phone
// started again from its memory). It stands for as long as they wait; the Configuration section has a card of its own
// (`../panels/RestartBar.tsx`), and while that is in sight this says nothing.

import { RotateCwIcon } from "lucide-react";

import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { menuShown } from "../../../store/ui";
import { useRestartWords } from "../panels/restartWords";
import { StageNote } from "./StageNote";

/** None while the menu's sheet lies over the page (`covered`). `onPressed`: its button goes, so the phone has the
 *  keys. */
export function RestartNote({ covered, onPressed }: { covered: boolean; onPressed: () => void }) {
  const store = useAppStore();
  const { shell } = useShellLayout();
  const configShown = useApp((s) => menuShown(s.menu) && s.menu.section === "config");
  const words = useRestartWords();
  if (words === null || covered || configShown) return null;
  return (
    <StageNote
      rank="restart"
      icon={<RotateCwIcon className="size-icon-sm text-warning" aria-hidden="true" />}
      acts={[
        {
          words: "Discard",
          act: () => {
            store.getState().discardPending();
            onPressed();
          },
        },
        {
          words: "Restart now",
          act: () => {
            void store.getState().restartNow();
            onPressed();
          },
        },
      ]}
      data-restart-bar="stage"
    >
      <span className="text-pretty">
        {words.title}
        {shell === "phone" ? null : <span className="text-muted-foreground">{`. ${words.named.join(", ")}`}</span>}
      </span>
    </StageNote>
  );
}
