// SPDX-License-Identifier: MPL-2.0
// A picture in its box: whole, enlarged in whole steps of the screen's pixels where it is small (crisp), shrunk where it
// is large. One with transparency, or of one bit, stands on white, as the phone's light screen showed it; a photo has no
// ground of its own. An animation plays, and stops to be stepped through; under reduced motion it starts stopped.

import { ChevronLeftIcon, ChevronRightIcon, PauseIcon, PlayIcon } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { reducedMotion } from "@ngfxe/ui-kit/env";
import { cn } from "@ngfxe/ui-kit/utils";

import { fit, type Picture } from "./pictures";

/** A frame that gives no time, or next to none, stands this long, ms (as the browsers play one). */
const LEAST_MS = 20;
const NO_TIME_MS = 100;

/** How long a frame stands. */
export function frameMs(ms: number): number {
  return ms < LEAST_MS ? NO_TIME_MS : ms;
}

/** The frame shown, and whether the animation runs. */
function usePlayer(picture: Picture) {
  const many = picture.frames.length > 1;
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(() => many && !reducedMotion());
  const rounds = useRef(0);
  const ms = frameMs(picture.frames[at]?.ms ?? 0);
  useEffect(() => {
    if (!playing || !many) return;
    const t = setTimeout(() => {
      const next = (at + 1) % picture.frames.length;
      if (next === 0) {
        rounds.current++;
        if (picture.loops > 0 && rounds.current >= picture.loops) {
          rounds.current = 0;
          setPlaying(false);
          return;
        }
      }
      setAt(next);
    }, ms);
    return () => {
      clearTimeout(t);
    };
  }, [playing, many, at, ms, picture]);
  return {
    at,
    playing,
    toggle: () => {
      // played to its end, it starts again
      if (!playing && at === picture.frames.length - 1) setAt(0);
      setPlaying(!playing);
    },
    step: (by: 1 | -1) => {
      setPlaying(false);
      setAt((at + by + picture.frames.length) % picture.frames.length);
    },
  };
}

/** `name`: what the picture is called for a person who does not see it. */
export function PictureView({ picture, name, className }: { picture: Picture; name: string; className?: string }) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [room, setRoom] = useState<{ width: number; height: number } | null>(null);
  const { at, playing, toggle, step } = usePlayer(picture);
  const frame = picture.frames[at];

  useLayoutEffect(() => {
    const el = box.current;
    if (el === null) return;
    const measure = () => {
      setRoom({ width: el.clientWidth, height: el.clientHeight });
    };
    measure();
    if (typeof ResizeObserver !== "function") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      ro.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    const on = canvas.current?.getContext("2d");
    if (!on || frame === undefined) return;
    on.clearRect(0, 0, picture.width, picture.height);
    if (picture.ground) {
      on.fillStyle = "white";
      on.fillRect(0, 0, picture.width, picture.height);
    }
    on.drawImage(frame.image, 0, 0);
  }, [frame, picture]);

  const shown = room === null || room.width === 0 ? null : fit(picture, room, window.devicePixelRatio || 1);
  return (
    <div className={cn("flex min-w-0 flex-col gap-2", className)} data-slot="picture-view">
      <div
        ref={box}
        className={cn(
          "relative flex aspect-4/3 w-full items-center justify-center overflow-hidden rounded-lg",
          !picture.photo && "bg-tint",
        )}
        // a photo's box is its own shape (an upright one's a square at most), so it stands edge to edge
        style={{
          maxHeight: "calc(var(--view-h) * 0.5)",
          ...(picture.photo ? { aspectRatio: String(Math.max(1, picture.width / picture.height)) } : {}),
        }}
      >
        <canvas
          ref={canvas}
          width={picture.width}
          height={picture.height}
          role="img"
          aria-label={name}
          data-crisp={shown?.crisp === true ? "" : undefined}
          className={cn("absolute", picture.photo && "rounded-lg", shown === null && "invisible")}
          style={{
            width: shown?.width,
            height: shown?.height,
            imageRendering: shown?.crisp === true ? "pixelated" : "auto",
          }}
        />
      </div>
      {picture.frames.length > 1 ? (
        <div className="flex items-center gap-1" role="group" aria-label="Animation">
          <Button variant="secondary" size="sm" onClick={toggle}>
            {playing ? <PauseIcon /> : <PlayIcon />} {playing ? "Pause" : "Play"}
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Previous frame"
            onClick={() => {
              step(-1);
            }}
          >
            <ChevronLeftIcon />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Next frame"
            onClick={() => {
              step(1);
            }}
          >
            <ChevronRightIcon />
          </Button>
          <span className="ml-1 text-note text-muted-foreground tabular-nums">
            Frame {at + 1} of {picture.frames.length}
          </span>
        </div>
      ) : null}
    </div>
  );
}
