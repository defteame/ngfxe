// SPDX-License-Identifier: MPL-2.0
// The camera and microphone asks when the phone uses them (`../../../store/live.ts`): at the stage's top right, or over
// its top on an upright phone's window, or in the strip over the bar where the view has one round it
// (`../stage/NoteStrip.tsx`), a bar for a kind while it is requested, refused, or kept to the phone's own
// while in use, one bar at a time (two would cover keys): the one the browser asks about now, else the camera's, and the
// next as that goes:
// - asking: "The phone requests access to your camera", "Allow it in the browser's prompt.", *Test card* (the desktop
//   app asks in its own dialog, `../dialogs/MediaAccessDialog.tsx`);
// - denied: "Camera access is blocked" and where to allow it (`mediaWhere.ts`), said as a refusal without asking where
//   it came at once, **Ask again**, *Test card*; or "No camera found", "Your camera is busy" where that is why;
// - declined: "The phone sees a test card", *Use your camera* (none where the desktop's kept answer is Don't allow).
//   The microphone's the same, with the test sound. A grant the browser kept opens with no bar; each bar goes when the
//   phone stops using its kind and is there again at its next use. By its × (Close: it may lie over the display) it goes
//   until it has something else to say. After them, the compass's ask to be turned while it calibrates
//   (`./CompassAsk.tsx`).

import { CameraIcon, MicIcon, XIcon } from "lucide-react";
import { useContext, useMemo } from "react";
import { createPortal } from "react-dom";

import { Button } from "@ngfxe/ui-kit/components/button";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";
import { blockedBody, iosBrowser, type IosBrowser } from "../../../model/options/mediaWhere";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore } from "../../../store/context";
import type { AskSide, LiveKind } from "../../../store/state";
import { NoteStripContext } from "../stage/NoteStrip";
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

/** Words longer than this take the bar's whole width, their buttons under them: beside the buttons they'd be a tall
 *  column. */
const LONG = 60;

function KindBar({
  kind,
  a,
  words,
  strip,
}: {
  kind: LiveKind;
  a: AskSide;
  words: NonNullable<ReturnType<typeof askWords>>;
  /** Whether it is a part of the strip, else a card of its own over the stage. */
  strip: boolean;
}) {
  const store = useAppStore();
  const Icon = kind === "camera" ? CameraIcon : MicIcon;
  const act = store.getState;
  return (
    <div
      role={a.state === "denied" ? "alert" : "status"}
      aria-label={words.title}
      className={cn(
        "flex flex-col gap-2 text-body",
        strip
          ? "px-3 py-2"
          : // as tall as its place lets it be (`../stage/docks.ts`), the rest scrolled
            [FLOATING, "pointer-events-auto min-h-0 w-full overflow-y-auto border-warning/30 p-3"],
      )}
      data-media-ask={kind}
      // what of several is seen there (`../stage/NoteStrip.module.css`)
      data-rank={strip ? "media" : undefined}
      data-ask-state={a.state}
      // toasts keep clear of it (the kit's lane)
      data-toast-clear=""
    >
      <span className="flex items-center gap-2 font-medium">
        <Icon className="size-4 shrink-0 text-warning" aria-hidden="true" />
        {words.title}
        <Button
          variant="ghost"
          size="icon-sm"
          className="-my-1.5 -mr-1.5 ml-auto"
          aria-label="Close"
          onClick={() => {
            act().closeAskBar(kind);
          }}
        >
          <XIcon />
        </Button>
      </span>
      {/* the buttons at a few words' side where both fit, else under them: the bar no taller than it must be */}
      <div className="flex flex-wrap items-center justify-end gap-x-3 gap-y-2">
        <span
          className={cn(
            "shrink grow text-note text-muted-foreground",
            words.body.length > LONG ? "basis-full" : "basis-32",
          )}
        >
          {words.body}
        </span>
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
    </div>
  );
}

/** The bar that stands now: what the browser asks about, else the camera's, the microphone's, the compass's. */
export function MediaAskBar() {
  const asks = useApp((s) => s.asks);
  const host = useApp((s) => hostCan(s, "host_capture"));
  const browser = useMemo(() => iosBrowser(navigator.userAgent, navigator.maxTouchPoints), []);
  const bars = (["camera", "mic"] as const).flatMap((kind) => {
    const a = asks[kind];
    const words = a.closed ? null : askWords(kind, a, host, browser);
    return words === null ? [] : [{ kind, a, words }];
  });
  const now = bars.find((b) => b.a.state === "asking") ?? bars[0];
  const strip = useContext(NoteStripContext);
  if (now !== undefined && strip !== null) return createPortal(<KindBar key={now.kind} {...now} strip />, strip);
  return (
    // in the stage's column or over its top (`../stage/StageArea.tsx`)
    <div className="contents" data-media-asks="">
      {now ? <KindBar key={now.kind} {...now} strip={false} /> : <CompassAsk />}
    </div>
  );
}
