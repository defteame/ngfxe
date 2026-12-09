// SPDX-License-Identifier: MPL-2.0
// A file's thumbnail in a list's row: its picture once made, else its kind's icon in the same box, so a row never moves
// as its picture comes. Asked for while the row is in view alone. The file's name is the row's: the thumbnail has none.

import { useEffect, useRef, useState } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import { KindIcon } from "./KindIcon";
import { shownAsPicture } from "./pictures";
import type { ThumbArt, Thumbs } from "./thumbs";
import type { FileKind, FileView } from "./types";

/** `thumbs`: the list's; `version`: what changes when the file's bytes do (its checksum); `kinds`: those the host's
 *  decoder shows beside the page's own; `symbol`: the kind whose icon stands where there is no picture (none: the file's);
 *  `side`: its own, CSS pixels (none: a row's). */
export function Thumb({
  file,
  thumbs,
  version,
  kinds,
  symbol,
  side,
  className,
}: {
  file: FileView;
  thumbs: Thumbs;
  version: string | number;
  kinds?: readonly FileKind[];
  symbol?: FileKind;
  side?: number;
  className?: string;
}) {
  const box = useRef<HTMLSpanElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const key = `${file.id} ${version}`;
  const picture = shownAsPicture(file.kind, kinds);
  const [made, setMade] = useState<{ key: string; art: ThumbArt | null } | null>(null);
  const kept = picture ? thumbs.ready(key) : null;
  const art = kept ?? (made?.key === key ? made.art : null);

  // asked for once the row is in view, and no more once it has left
  const latest = useRef(file);
  useEffect(() => {
    latest.current = file;
  });
  const wanted = picture && art === null && kept === undefined;
  useEffect(() => {
    const el = box.current;
    if (!wanted || el === null) return;
    let drop: (() => void) | null = null;
    const ask = () => {
      drop ??= thumbs.want(key, latest.current, (a) => {
        setMade({ key, art: a });
      });
    };
    const leave = () => {
      drop?.();
      drop = null;
    };
    if (typeof IntersectionObserver !== "function") {
      ask();
      return leave;
    }
    const io = new IntersectionObserver((seen) => {
      if (seen.at(-1)?.isIntersecting === true) ask();
      else leave();
    });
    io.observe(el);
    return () => {
      io.disconnect();
      leave();
    };
  }, [wanted, key, thumbs]);

  useEffect(() => {
    const on = canvas.current?.getContext("2d");
    if (!on || art === null) return;
    on.clearRect(0, 0, thumbs.side, thumbs.side);
    on.drawImage(art.image, 0, 0);
  }, [art, thumbs]);

  return (
    <span
      ref={box}
      aria-hidden="true"
      data-slot="thumb"
      data-picture={art === null ? undefined : ""}
      style={side === undefined ? undefined : { width: side, height: side }}
      className={cn(
        "relative flex size-finger shrink-0 items-center justify-center overflow-hidden rounded-md bg-tint text-muted-foreground",
        className,
      )}
    >
      {art === null ? (
        <KindIcon kind={symbol ?? file.kind} className="size-icon" />
      ) : (
        <canvas ref={canvas} width={thumbs.side} height={thumbs.side} className="size-full" />
      )}
    </span>
  );
}
