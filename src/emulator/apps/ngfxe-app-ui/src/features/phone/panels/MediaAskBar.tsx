// SPDX-License-Identifier: MPL-2.0
// The camera and microphone asks when the phone uses them (`../../../store/live.ts`): at the stage's top right, beside
// the phone, a bar per kind while it is requested, refused, or kept to the phone's own while in use:
// - asking: "The phone requests access to your camera", "Allow it in the browser's prompt.", *Test card* (the desktop
//   app asks in its own dialog, `../dialogs/MediaAccessDialog.tsx`);
// - denied: "Camera access is blocked" and where to allow it (`mediaWhere.ts`), said as a refusal without asking where
//   it came at once, **Ask again**, *Test card*; or "No camera found", "Your camera is busy" where that is why;
// - declined: "The phone sees a test card", *Use your camera* (none where the desktop's kept answer is Don't allow).
//   The microphone's the same, with the test sound. A grant the browser kept opens with no bar; each bar goes when the
//   phone stops using its kind. Below them, the compass's ask to be turned while it calibrates (`./CompassAsk.tsx`).

import { CameraIcon, MicIcon } from "lucide-react";
import { useMemo } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";
import { blockedBody, iosBrowser, type IosBrowser } from "../../../model/options/mediaWhere";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore } from "../../../store/context";
import type { AskSide, LiveKind } from "../../../store/state";
import { CompassAsk } from "./CompassAsk";

/** A kind's bar words, or null where it shows none (`browser`: on iOS, Safari or another app). */
export function askWords(
  kind: LiveKind,
  a: AskSide,
  host: boolean,
  browser: IosBrowser | null = null,
): { title: string; body: string; allow: string | null; keep: string | null } | null {
  const [one, One, own, keep] =
    kind === "camera"
      ? ["camera", "Camera", "a test card", "Test card"]
      : ["microphone", "Microphone", "the built-in sound", "Test sound"];
  const sees = kind === "camera" ? "sees" : "hears";
  switch (a.state) {
    case "asking":
      // a prompt left open after the phone is done: the browser's stays, the bar goes; the desktop app asks in its own
      // dialog
      if (!a.prompt || !a.inUse || host) return null;
      return {
        title: `The phone requests access to your ${one}`,
        body: "Allow it in the browser's prompt.",
        allow: null,
        keep,
      };
    case "denied": {
      if (!a.inUse) return null;
      const [title, body] =
        a.reason === "missing"
          ? [`No ${one} found`, `Connect a ${one}, then Ask again.`]
          : a.reason === "busy"
            ? [`Your ${one} is busy`, `Close the app using it, then Ask again.`]
            : a.reason === "failed"
              ? [`Your ${one} is not available`, `${a.refusal ?? `The ${one} did not start`}.`]
              : host
                ? [
                    `${One} access is blocked`,
                    `Allow it in Windows Settings › Privacy & security › ${One}, then Ask again.`,
                  ]
                : [`${One} access is blocked`, blockedBody(One, browser, a.unasked)];
      return { title, body, allow: "Ask again", keep };
    }
    case "declined":
      // kept to the phone's own by the person's kept answer (the desktop's Don't allow): no bar
      if (!a.inUse || a.answered) return null;
      return {
        title: `The phone ${sees} ${own}`,
        body: "Not requested again until the phone restarts.",
        allow: `Use your ${one}`,
        keep: null,
      };
    case "idle":
    case "live":
      return null;
  }
}

function KindBar({ kind }: { kind: LiveKind }) {
  const store = useAppStore();
  const a = useApp((s) => s.asks[kind]);
  const host = useApp((s) => hostCan(s, "host_capture"));
  const browser = useMemo(() => iosBrowser(navigator.userAgent, navigator.maxTouchPoints), []);
  const words = askWords(kind, a, host, browser);
  if (words === null) return null;
  const Icon = kind === "camera" ? CameraIcon : MicIcon;
  const act = store.getState;
  return (
    <div
      role={a.state === "denied" ? "alert" : "status"}
      aria-label={words.title}
      className={cn(FLOATING, "pointer-events-auto flex w-full flex-col gap-2 border-warning/30 p-3 text-body")}
      data-media-ask={kind}
      data-ask-state={a.state}
      // toasts keep clear of it (the kit's lane)
      data-toast-clear=""
    >
      <span className="flex items-center gap-2 font-medium">
        <Icon className="size-4 shrink-0 text-warning" aria-hidden="true" />
        {words.title}
      </span>
      <span className="text-note text-muted-foreground">{words.body}</span>
      <div className="flex flex-wrap items-center justify-end gap-2">
        {words.keep !== null ? (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              act().declineAsked(kind);
            }}
          >
            {words.keep}
          </Button>
        ) : null}
        {words.allow !== null ? (
          <Button
            size="sm"
            onClick={() => {
              act().allowAsked(kind);
            }}
          >
            {words.allow}
          </Button>
        ) : null}
      </div>
    </div>
  );
}

/** The bars: the camera's above the microphone's, the compass's below. */
export function MediaAskBar() {
  return (
    // in the stage's cards beside the phone (`../stage/StageArea.tsx`), each ask one of them
    <div className="contents" data-media-asks="">
      <KindBar kind="camera" />
      <KindBar kind="mic" />
      <CompassAsk />
    </div>
  );
}
