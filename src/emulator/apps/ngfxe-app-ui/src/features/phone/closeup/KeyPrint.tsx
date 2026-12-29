// SPDX-License-Identifier: MPL-2.0
// What is printed on a key of the phone close up (`./CloseUp.tsx`): its sign or its word from the list of keys
// (`../../../model/skin/keys.ts`), at the page's own sizes, and on a keyboard's key what it types with Shift and Chr.

import type { CSSProperties } from "react";

import { asteriskPath } from "../../../model/skin/asterisk";
import { HANDSET } from "../../../model/skin/handset";
import { keyInfo } from "../../../model/skin/keys";
import { MARK_WEIGHT, markLines } from "../../../model/skin/marks";
import { cn } from "@ngfxe/ui-kit/utils";
import styles from "./CloseUp.module.css";

/** The way a chevron points, in a box of 24 units. */
export const CHEVRON = {
  up: "M5 15.5L12 8.5L19 15.5",
  down: "M5 8.5L12 15.5L19 8.5",
  left: "M15.5 5L8.5 12L15.5 19",
  right: "M8.5 5L15.5 12L8.5 19",
} as const;

/** What a keyboard's keys do with Chr beside a sign they type: drawn, as on the phone, in the colour of Chr's own
 *  name. */
const WITH_CHR: Readonly<Record<string, { title: string; d: string }>> = {
  "kb-equals": {
    title: "synchronise",
    d: "M5 13A7 7 0 0 1 17 7M19 11A7 7 0 0 1 7 17M17 3V7H13M7 21V17H11",
  },
  "kb-up": { title: "zoom in", d: "M8 9.5A6 6 0 1 0 20 9.5A6 6 0 1 0 8 9.5M9.6 14L4 20M14 7V12M11.5 9.5H16.5" },
  "kb-down": { title: "zoom out", d: "M8 9.5A6 6 0 1 0 20 9.5A6 6 0 1 0 8 9.5M9.6 14L4 20M11.5 9.5H16.5" },
  "kb-left": { title: "Bluetooth", d: "M7 7.5L17 16.5L12 21V3L17 7.5L7 16.5" },
  "kb-right": { title: "infrared", d: "M5 5V19M5 8H10V16H5M14 12H14.01M17.5 12H17.51M21 12H21.01" },
  "kb-space": {
    title: "light",
    d: "M8.4 12A3.6 3.6 0 1 0 15.6 12A3.6 3.6 0 1 0 8.4 12M12 4V6M12 18V20M4 12H6M18 12H20M6.3 6.3L7.7 7.7M16.3 16.3L17.7 17.7M6.3 17.7L7.7 16.3M16.3 7.7L17.7 6.3",
  },
};

/** A drawing in lines, `size` CSS pixels. */
function Lines({ d, size, weight = MARK_WEIGHT }: { d: string; size: number; weight?: number }) {
  return (
    <svg
      className={styles.lines}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      strokeWidth={weight}
      aria-hidden="true"
    >
      <path d={d} />
    </svg>
  );
}

/** A print's size, CSS pixels: what its key has room for, no size of the page's own type. */
const sized = (px: number) => ({ "--print-size": `${String(px)}px` }) as CSSProperties;

/** The key's own sign or word: `size` the largest its word is printed. */
function Own({ name, title, size, w, h }: { name: string; title: string; size: number; w: number; h: number }) {
  const info = keyInfo(name);
  const mark = info?.mark;
  if (mark === "up" || mark === "down" || mark === "left" || mark === "right")
    return <Lines d={CHEVRON[mark]} size={h < 30 ? 16 : 20} />;
  if (mark === "call" || mark === "end")
    return (
      <svg
        className={mark === "call" ? styles.call : styles.end}
        width={26}
        height={26}
        viewBox="0 0 24 24"
        aria-hidden="true"
      >
        <path d={HANDSET} transform={mark === "call" ? "rotate(45 12 12)" : undefined} />
      </svg>
    );
  // the middle of a five-way key among others
  if (name === "select" || name === "kb-stick")
    return (
      <span className={styles.sized} style={sized(14)}>
        OK
      </span>
    );
  if (mark === "bar") return <span className={styles.bar} style={{ width: `${String(Math.min(64, w * 0.4))}px` }} />;
  // a phone's own keys beside its display by their names: a sign alone would have to be learnt
  const word = named(name, title);
  if (word !== null && w >= 44) return <Word word={word} size={size} w={w} h={h} />;
  if (mark !== undefined) return <Lines d={markLines(mark)} size={20} />;
  const label = printed(name, title);
  if (label === "*")
    return (
      <svg className={styles.fill} width={18} height={18} viewBox="0 0 18 18" aria-hidden="true">
        <path d={asteriskPath(9, 9, 7, 2)} />
      </svg>
    );
  return (
    <span className={styles.sized} style={sized(fitted(label, size, w))}>
      {label}
    </span>
  );
}

/** A key's name, in two lines where one would be printed small and the key has the height. */
function Word({ word, size, w, h }: { word: string; size: number; w: number; h: number }) {
  const one = fitted(word, size, w);
  const lines = word.split(" ");
  const two = Math.min(...lines.map((l) => fitted(l, size, w)));
  if (one >= 11 || lines.length !== 2 || h < 34)
    return (
      <span className={styles.sized} style={sized(one)}>
        {word}
      </span>
    );
  return (
    <span className={cn(styles.lined, styles.sized)} style={sized(two)}>
      {lines.map((l) => (
        <span key={l}>{l}</span>
      ))}
    </span>
  );
}

/** What a key beside the display is called on it: by its phone's own guide (`Desk key`: *Desk*), else its name in the
 *  keyboard's list; null for a keyboard's key, which has its own sign. */
function named(name: string, title: string): string | null {
  if (name.startsWith("kb-") || name.startsWith("cba")) return null;
  const own = title.endsWith(" key") && title !== keyInfo(name)?.title ? title.replace(/ key$/, "") : undefined;
  return own ?? keyInfo(name)?.line ?? null;
}

/** The word on a key that has no sign. */
function printed(name: string, title: string): string {
  const label = keyInfo(name)?.label ?? "";
  return named(name, title) ?? (label === "" ? title : label);
}

/** The size a word is printed on a key `w` wide, `size` at most: a little over half its size a letter. */
export function fitted(word: string, size: number, w: number): number {
  if (word.length <= 1) return Math.min(18, size + 3);
  return Math.max(8, Math.min(size, (w - Math.min(10, w * 0.12)) / (word.length * 0.58)));
}

/** One size for a row of keys that belong together: what the longest of their words has room for. */
export function together(row: readonly { name: string; title: string; w: number }[], size: number): number {
  return Math.min(size, ...row.map((k) => fitted(printed(k.name, k.title), size, k.w)));
}

/** A key's print on a cap of `w × h` CSS pixels, its words `size` at most. */
export function KeyPrint({
  name,
  title,
  size,
  w,
  h,
}: {
  name: string;
  title: string;
  size: number;
  w: number;
  h: number;
}) {
  const info = keyInfo(name);
  const chr = WITH_CHR[name];
  const { shift, chr: typed } = info?.signs ?? {};
  const more = shift !== undefined || typed !== undefined || chr !== undefined;
  const own = <Own name={name} title={title} size={size} w={w} h={h} />;
  // the Chr key in the colour of what it gives
  if (!more) return <span className={name === "kb-func" ? styles.chr : styles.own}>{own}</span>;
  // the key's own sign at the left, the one typed with Shift over the one typed with Chr at the right; on a low key the
  // two in one line
  const low = h < 30;
  const second = chr !== undefined ? <Lines d={chr.d} size={12} weight={2.2} /> : typed;
  return (
    <>
      <span
        className={styles.own}
        // an arrow on a key with room for both keeps its middle
        style={
          w < 70 && !(chr !== undefined && w >= 48 && h >= 44)
            ? { left: 0, right: "auto", width: `${String(Math.round(w * (low ? 0.56 : 0.72)))}px` }
            : undefined
        }
      >
        {own}
      </span>
      {shift === undefined ? null : <span className={styles.shift}>{shift}</span>}
      {second === undefined ? null : (
        <span
          className={styles.withChr}
          style={low ? { top: `${String(h / 2 - 7)}px`, right: shift === undefined ? "4px" : "38%" } : undefined}
        >
          {second}
        </span>
      )}
    </>
  );
}
