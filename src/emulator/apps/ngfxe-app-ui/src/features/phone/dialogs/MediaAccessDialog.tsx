// SPDX-License-Identifier: MPL-2.0
// The desktop app's own question the first time a phone uses this computer's camera or microphone (when a browser would
// ask, `../../../store/live.ts`): "Let My 6220 use your camera?", Allow (now and from then on, unasked) or Don't allow
// (the test card or sound stays, LIVE off). The answer is kept with the phone (`camera_access`, `mic_access`) and
// changed in Status or the configuration. The camera's first when both wait; a page never shows it (the browser asks).

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { mediaTitle } from "../../../model/options/mediaLive";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore } from "../../../store/context";
import type { AskSide, LiveKind } from "../../../store/state";
import { cardOf } from "../../../store/phones";

/** The kind asked about now (its own question, the phone using it), the camera's first. */
function askedKind(asks: { camera: AskSide; mic: AskSide }, host: boolean): LiveKind | null {
  if (!host) return null;
  const waits = (a: AskSide) => a.state === "asking" && a.prompt && a.inUse;
  return waits(asks.camera) ? "camera" : waits(asks.mic) ? "mic" : null;
}

/** The question's words for `kind` and the phone `name` (`camera`: whether it has one). */
function accessWords(kind: LiveKind, name: string, camera: boolean): { title: string; body: string } {
  return {
    title: `Let ${name} use your ${kind === "camera" ? "camera" : "microphone"}?`,
    body: `Change it later in Status › ${mediaTitle(camera)}.`,
  };
}

export function MediaAccessDialog() {
  const store = useAppStore();
  const host = useApp((s) => hostCan(s, "host_capture"));
  const asks = useApp((s) => s.asks);
  const name = useApp((s) => cardOf(s, s.phone?.key ?? null)?.name ?? "this phone");
  const camera = useApp((s) => s.phone?.face.abilities.camera !== false);
  const kind = askedKind(asks, host);
  const words = kind === null ? null : accessWords(kind, name, camera);
  return (
    <AlertDialog
      open={kind !== null}
      onOpenChange={(o) => {
        // dismissed (Escape) with the question standing, not answered: the phone keeps its own for this run and nothing
        // is kept (the next run asks again)
        const standing = askedKind(store.getState().asks, host);
        if (!o && standing !== null) store.getState().declineAsked(standing);
      }}
    >
      <AlertDialogContent data-media-question={kind ?? undefined}>
        <AlertDialogHeader>
          <AlertDialogTitle>{words?.title}</AlertDialogTitle>
          <AlertDialogDescription>{words?.body}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel
            onClick={() => {
              if (kind !== null) store.getState().answerAccess(kind, false);
            }}
          >
            Don&apos;t allow
          </AlertDialogCancel>
          <AlertDialogAction
            onClick={() => {
              if (kind !== null) store.getState().answerAccess(kind, true);
            }}
          >
            Allow
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
