// SPDX-License-Identifier: MPL-2.0
// The ways a phone held sideways is shown on a phone's window, in its View sheet: one a row, a small drawing of it
// before its name.

import type { ReactNode } from "react";
import { CheckIcon } from "lucide-react";

import { cn } from "@ngfxe/ui-kit/utils";

/** A drawing's parts: the display, a key, the phone's own body. */
const Lcd = (p: { x: number; y: number; w: number; h: number }) => (
  <rect x={p.x} y={p.y} width={p.w} height={p.h} rx={1.5} className="fill-current" />
);
const Keys = ({
  x,
  y,
  w,
  rows,
  cols,
  h = 3,
}: {
  x: number;
  y: number;
  w: number;
  rows: number;
  cols: number;
  h?: number;
}) => {
  const k = (w - (cols - 1) * 1.5) / cols;
  return (
    <>
      {Array.from({ length: rows * cols }, (_, i) => (
        <rect
          key={i}
          x={x + (i % cols) * (k + 1.5)}
          y={y + Math.floor(i / cols) * (h + 1.5)}
          width={k}
          height={h}
          rx={0.8}
          className="fill-current opacity-45"
        />
      ))}
    </>
  );
};

/** Each way in a box of 72 by 44. */
const DRAWN: Readonly<Record<string, ReactNode>> = {
  "as-drawn": (
    <>
      <Lcd x={4} y={3} w={64} h={21} />
      <Keys x={4} y={27} w={64} rows={3} cols={8} h={3.7} />
    </>
  ),
  "as-photo": (
    <>
      <Lcd x={8} y={2} w={56} h={18.7} />
      <rect x={4} y={23} width={64} height={19} rx={2.5} className="fill-current opacity-20" />
      <Keys x={7} y={25.5} w={58} rows={3} cols={10} h={3.4} />
    </>
  ),
  "as-whole": (
    <>
      <rect x={9} y={2} width={54} height={40} rx={4} className="fill-current opacity-20" />
      <Lcd x={16} y={6} w={37} h={12.3} />
      <Keys x={14} y={25} w={44} rows={3} cols={9} h={3} />
    </>
  ),
  "as-upright": (
    <>
      <rect x={22.5} y={0.5} width={27} height={43} rx={3} className="fill-none stroke-current opacity-45" />
      <Lcd x={24.5} y={3} w={23} h={8} />
      <Keys x={24.5} y={14} w={23} rows={6} cols={4} h={3} />
    </>
  ),
};

export function ShownAsTiles({
  items,
  onChosen,
}: {
  items: readonly { id: string; words: string; on?: boolean | undefined; run: () => void }[];
  /** One was chosen: the sheet gives way to it. */
  onChosen: () => void;
}) {
  return (
    <div role="radiogroup" aria-label="Shown as" data-shown-as="" className="flex flex-col gap-1 py-2">
      {items.map(({ id, words, on, run }) => (
        <button
          key={id}
          type="button"
          role="radio"
          aria-checked={on === true}
          data-item={id}
          onClick={() => {
            onChosen();
            run();
          }}
          className={cn(
            "flex min-h-target items-center gap-3 rounded-lg px-2 text-left text-note",
            on === true ? "bg-primary-tint text-foreground" : "active:bg-accent text-muted-foreground",
          )}
        >
          <svg viewBox="0 0 72 44" width={62} height={38} aria-hidden="true" className="flex-none">
            {DRAWN[id]}
          </svg>
          <span className="flex-1 text-foreground">{words}</span>
          {on === true ? <CheckIcon aria-hidden="true" size={18} className="mr-1 flex-none text-primary" /> : null}
        </button>
      ))}
    </div>
  );
}
