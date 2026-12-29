// SPDX-License-Identifier: MPL-2.0
// A small drawing of each way a phone is shown, before its name in the View sheet (`./ViewSheet.tsx`): of a phone whose
// large display has a keyboard laid out under it, and of one that has a few keys there alone.

import type { ReactNode } from "react";

/** A drawing's parts: the display, keys in rows, the phone's own body. */
const Lcd = (p: { x: number; y: number; w: number; h: number }) => (
  <rect x={p.x} y={p.y} width={p.w} height={p.h} rx={1} className="fill-current opacity-80" />
);
const Body = (p: { x: number; y: number; w: number; h: number; rx?: number }) => (
  <rect x={p.x} y={p.y} width={p.w} height={p.h} rx={p.rx ?? 2.5} className="fill-current opacity-25" />
);
function Keys({ x, y, w, rows, cols, h }: { x: number; y: number; w: number; rows: number; cols: number; h: number }) {
  const k = (w - (cols - 1)) / cols;
  return Array.from({ length: rows * cols }, (_, i) => (
    <rect
      key={i}
      x={x + (i % cols) * (k + 1)}
      y={y + Math.floor(i / cols) * (h + 1)}
      width={k}
      height={h}
      rx={0.5}
      className="fill-current opacity-45"
    />
  ));
}

/** A drawing in its box of 44 by 28. */
const Sign = ({ children }: { children: ReactNode }) => (
  <svg viewBox="0 0 44 28" width={44} height={28} aria-hidden="true" className="flex-none">
    {children}
  </svg>
);

/** The large display with a keyboard under it, and its picture. */
const WITH_KEYBOARD: Readonly<Record<string, ReactNode>> = {
  "as-large": (
    <Sign>
      <Lcd x={0} y={1} w={44} h={14} />
      <Keys x={0} y={17} w={44} rows={3} cols={8} h={2.6} />
    </Sign>
  ),
  "as-keyboard": (
    <Sign>
      <Lcd x={3} y={1} w={38} h={12} />
      <Body x={0} y={14.5} w={44} h={12.5} rx={1.5} />
      <Keys x={2} y={16.5} w={40} rows={3} cols={10} h={2.2} />
    </Sign>
  ),
  "as-whole": (
    <Sign>
      <Body x={4} y={1} w={36} h={26} />
      <Lcd x={9} y={3.5} w={26} h={8.5} />
      <Keys x={7} y={15.5} w={30} rows={3} cols={8} h={2.2} />
    </Sign>
  ),
  "as-upright": (
    <Sign>
      <Body x={14} y={0} w={16} h={28} rx={2} />
      <Lcd x={15.5} y={1.5} w={13} h={5} />
      <Keys x={15.5} y={14} w={13} rows={4} cols={4} h={2.2} />
    </Sign>
  ),
};

/** The large display with one line of keys under it. */
const WITH_KEYS: Readonly<Record<string, ReactNode>> = {
  "as-large": (
    <Sign>
      <Lcd x={0} y={1} w={44} h={21} />
      <Body x={0} y={23.5} w={44} h={3.5} rx={1} />
    </Sign>
  ),
  "as-whole": (
    <Sign>
      <Body x={0} y={2} w={44} h={24} rx={5} />
      <Lcd x={8} y={5.5} w={28} h={17} />
    </Sign>
  ),
  "as-upright": (
    <Sign>
      <Lcd x={14} y={1} w={16} h={9} />
      <Body x={14} y={12} w={16} h={15} rx={1.5} />
    </Sign>
  ),
};

/** The drawings of a phone's ways, by their rows' ids. */
export const waySigns = (keyboard: boolean): Readonly<Record<string, ReactNode>> =>
  keyboard ? WITH_KEYBOARD : WITH_KEYS;
