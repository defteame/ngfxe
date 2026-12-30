// SPDX-License-Identifier: MPL-2.0
// LIVE while this device's camera or microphone is the phone's; a click lets them go. With the bar hidden its arrow says
// it (`../shell/BarCorner.tsx`), so it is never out of sight.

import { cn } from "@ngfxe/ui-kit/utils";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Badge } from "@ngfxe/ui-kit/components/badge";

import { liveWhat } from "../../../model/status/meterWords";
import { useApp, useAppStore } from "../../../store/context";

/** This device's camera or microphone in use: a red mark while the phone has it, its title naming what is in use and
 *  that a click stops it ("Camera in use (…) — click to stop"). Never cut short or dropped: the privacy mark stays in
 *  view. A click lets them go at once (one asked for on demand is not asked again this run). `words`: with what is live
 *  (a narrow bar has the word alone; the rest is its title's and assistive technology's). */
export function LivePill({
  camera,
  mic,
  words = true,
}: {
  camera: string | null;
  mic: string | null;
  words?: boolean;
}) {
  const store = useAppStore();
  const live = useApp((s) => s.live);
  const what = liveWhat(camera !== null, mic !== null);
  if (what === null) return null;
  const about = (name: string, a: { name: string; description: string } | null) =>
    a?.name === name && a.description !== "" ? `${name}, ${a.description}` : name;
  const title =
    camera !== null && mic !== null
      ? `Camera (${about(camera, live.camera.attached)}) and microphone (${about(mic, live.mic.attached)}) in use`
      : camera !== null
        ? `Camera in use (${about(camera, live.camera.attached)})`
        : `Microphone in use (${about(mic ?? "", live.mic.attached)})`;
  return (
    <Badge
      variant="live"
      size="note"
      bare
      className="shrink-0"
      role="status"
      title={`${title} — click to stop`}
      data-live=""
    >
      <button
        type="button"
        className={cn(
          interactive({ focus: "inside", icon: "none", dim: false }),
          "inline-flex h-full cursor-pointer items-center gap-1.5 rounded-sm px-1.5 whitespace-nowrap hover:brightness-110",
        )}
        aria-label={`Stop your ${what}`}
        data-live-stop=""
        onClick={() => {
          store.getState().stopLive();
        }}
      >
        <span className="size-1.5 animate-pulse rounded-full bg-current" aria-hidden="true" />
        LIVE{words ? ` ${what}` : <span className="sr-only"> {what}</span>}
      </button>
    </Badge>
  );
}
