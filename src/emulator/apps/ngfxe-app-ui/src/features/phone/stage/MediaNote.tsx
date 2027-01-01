// SPDX-License-Identifier: MPL-2.0
// What the phone wants of this device's camera or microphone when it uses them (`../panels/askWords.ts`), in the page's
// one place for such words (`./NoteStrip.tsx`), one kind at a time. It answers a press of the phone's own keys, so it
// folds into its sign on the phone's bar after eight seconds (`../panels/useAsks.ts`), which says it again. The next
// kind comes as one folds or is answered, after them the compass's (`./CompassNote.tsx`).

import { CameraIcon, MicIcon } from "lucide-react";
import { useContext, useEffect, useState } from "react";

import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useAppStore } from "../../../store/context";
import { useAsks, type Ask } from "../panels/useAsks";
import { CompassNote } from "./CompassNote";
import { NoteSeenContext, useOutranked } from "./NoteStrip";
import { StageNote, type NoteAct } from "./StageNote";

/** How long it is said, ms. */
export const ASK_SAID_MS = 8_000;

/** None while the menu's sheet lies over the page (`covered`). `onPressed`: its button goes, so the phone has the
 *  keys. */
export function MediaNote({ covered, onPressed }: { covered: boolean; onPressed: () => void }) {
  const now = useAsks().find((a) => !a.folded);
  if (covered) return null;
  if (now === undefined) return <CompassNote />;
  // each answer has its own eight seconds
  return <AskNote key={`${now.kind} ${now.state}`} ask={now} onPressed={onPressed} />;
}

function AskNote({ ask, onPressed }: { ask: Ask; onPressed: () => void }) {
  const { kind, state, words } = ask;
  const store = useAppStore();
  const { shell } = useShellLayout();
  // under the mouse, or with the keyboard in it, it stays; and unseen, under a word that goes before it or before the
  // phone has made room for it
  const [read, setRead] = useState(false);
  const under = useOutranked("media");
  const seen = useContext(NoteSeenContext);
  useEffect(() => {
    if (read || under || !seen) return;
    const timer = setTimeout(() => {
      store.getState().foldAsk(kind, true);
    }, ASK_SAID_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [store, kind, read, under, seen]);
  const act = (says: string | null, does: "declineAsked" | "allowAsked"): NoteAct[] =>
    says === null
      ? []
      : [
          {
            words: says,
            act: () => {
              store.getState()[does](kind);
              onPressed();
            },
          },
        ];
  const Icon = kind === "camera" ? CameraIcon : MicIcon;
  return (
    <StageNote
      rank="media"
      room="clear"
      alert={state === "denied"}
      icon={<Icon className="size-icon-sm text-warning" aria-hidden="true" />}
      acts={[...act(words.keep, "declineAsked"), ...act(words.allow, "allowAsked")]}
      onPointerEnter={(e) => {
        if (e.pointerType === "mouse") setRead(true);
      }}
      onPointerLeave={() => {
        setRead(false);
      }}
      onFocus={() => {
        setRead(true);
      }}
      onBlur={() => {
        setRead(false);
      }}
      data-media-ask={kind}
      data-ask-state={state}
    >
      <span className="text-pretty">
        {words.title}
        {/* on a phone the browser's own question lies over the page */}
        {state === "asking" && shell === "phone" ? null : (
          <span className="text-muted-foreground">{`. ${words.body}`}</span>
        )}
      </span>
    </StageNote>
  );
}
