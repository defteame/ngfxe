// SPDX-License-Identifier: MPL-2.0
// What is printed on a key of the phone close up (`./CloseUp.tsx`): its sign or its word from the list of keys
// (`../../../model/skin/keys.ts`), at the page's own sizes, and on a keyboard's key what it types with Shift and Chr.

import type { CSSProperties } from "react";

import type { KeyMark } from "../../../core/types";
import { asteriskPath } from "../../../model/skin/asterisk";
import { BOARD, isBoardKey, isMiddle, keyInfo, type ChrAct } from "../../../model/skin/keys";
import { markWord } from "../../../model/skin/marks";
import { cn } from "@ngfxe/ui-kit/utils";
import styles from "./CloseUp.module.css";
import { KeySign } from "./KeySign";
import { SignLines } from "./SignLines";

/** What a keyboard's keys do with Chr beside a sign they type: drawn, as on the phone, in the colour of Chr's own
 *  name. */
const WITH_CHR: Readonly<Record<ChrAct, string>> = {
  synchronise: "M5 13A7 7 0 0 1 17 7M19 11A7 7 0 0 1 7 17M17 3V7H13M7 21V17H11",
  "zoom in": "M8 9.5A6 6 0 1 0 20 9.5A6 6 0 1 0 8 9.5M9.6 14L4 20M14 7V12M11.5 9.5H16.5",
  "zoom out": "M8 9.5A6 6 0 1 0 20 9.5A6 6 0 1 0 8 9.5M9.6 14L4 20M11.5 9.5H16.5",
  Bluetooth: "M7 7.5L17 16.5L12 21V3L17 7.5L7 16.5",
  infrared: "M5 5V19M5 8H10V16H5M14 12H14.01M17.5 12H17.51M21 12H21.01",
  light:
    "M8.4 12A3.6 3.6 0 1 0 15.6 12A3.6 3.6 0 1 0 8.4 12M12 4V6M12 18V20M4 12H6M18 12H20M6.3 6.3L7.7 7.7M16.3 16.3L17.7 17.7M6.3 17.7L7.7 16.3M16.3 7.7L17.7 6.3",
};

/** A print's size, CSS pixels: what its key has room for, no size of the page's own type. */
export const printSize = (px: number) => ({ "--print-size": `${String(px)}px` }) as CSSProperties;

/** A key with a sign of the phone's own on it (`Face.marks`), and its size, CSS pixels. */
interface SignedKey {
  mark: KeyMark;
  name: string;
  title: string;
  w: number;
  h: number;
}

/** A name beside its key's sign: its size, the least that it is read in, and what is between the two (`.signed`). */
const NAME = { most: 11, least: 10, gap: 4 };

const signSize = ({ w, h }: Pick<SignedKey, "w" | "h">) => Math.round(Math.max(18, Math.min(30, w * 0.56, h * 0.5)));

/** The name that goes beside a key's sign, where that says nothing by itself, and the height that is left for it by what
 *  is drawn of the sign; null: none. */
function nameBeside(k: SignedKey) {
  const word = markWord(k.mark);
  const said = named(k.name, k.title);
  if (word === undefined || said === null) return null;
  const [top, foot] = word.ink;
  return { said, word, h: k.h - ((foot - top) * signSize(k)) / 24 - NAME.gap };
}

/** Whether the names of `keys` are printed beside their signs: only where each key whose sign says nothing by itself has
 *  the room, so that no key among them looks unlike the next one. */
export const signsNamed = (keys: readonly SignedKey[]): boolean =>
  keys.every((k) => {
    const beside = nameBeside(k);
    return beside === null || wordPrint(beside.said, NAME.most, k.w, beside.h).size >= NAME.least;
  });

/** A key's sign, and with `names` the key's name beside one that says nothing by itself. */
function Signed({ names, ...k }: SignedKey & { names: boolean }) {
  const size = signSize(k);
  const beside = names ? nameBeside(k) : null;
  if (beside === null) return <KeySign mark={k.mark} size={size} />;
  const { said, word, h } = beside;
  return (
    <span className={cn(styles.signed, word.at === "over" && styles.over)}>
      <KeySign mark={k.mark} size={size} ink={word.ink} />
      <Word word={said} size={NAME.most} w={k.w} h={h} />
    </span>
  );
}

/** Which of the keys beside the display a key is, from the top: a stroke for each, its own the bright one. */
function Nth({ nth, of }: { nth: number; of: number }) {
  return (
    <svg className={styles.nth} width={8} height={2.75 * of - 1} aria-hidden="true">
      {Array.from({ length: of }, (_, i) => (
        <rect key={i} data-nth={i === nth ? "" : undefined} y={2.75 * i} width={8} height={1.75} rx={0.875} />
      ))}
    </svg>
  );
}

/** The key's own sign or word: `size` the largest its word is printed. */
function Own({ name, title, size, w, h }: { name: string; title: string; size: number; w: number; h: number }) {
  const info = keyInfo(name);
  const mark = info?.mark;
  if (mark === "up" || mark === "down" || mark === "left" || mark === "right")
    return <KeySign mark={mark} size={h < 30 ? 16 : 20} />;
  if (mark === "call" || mark === "end") return <KeySign mark={mark} size={26} />;
  // the middle of a five-way key among others
  if (isMiddle(name))
    return (
      <span className={styles.sized} style={printSize(14)}>
        OK
      </span>
    );
  if (mark === "bar") return <span className={styles.bar} style={{ width: `${String(Math.min(64, w * 0.4))}px` }} />;
  // a phone's own keys beside its display by their names: a sign alone would have to be learnt
  const word = named(name, title);
  if (word !== null && w >= 34) return <Word word={word} size={w < 44 ? Math.min(11, size) : size} w={w} h={h} />;
  if (mark !== undefined) return <KeySign mark={mark} size={20} />;
  const label = printed(name, title);
  if (label === "*")
    return (
      <svg className={styles.fill} width={18} height={18} viewBox="0 0 18 18" aria-hidden="true">
        <path d={asteriskPath(9, 9, 7, 2)} />
      </svg>
    );
  return (
    <span className={styles.sized} style={printSize(fitted(label, size, w))}>
      {label}
    </span>
  );
}

/** The height of two lines of a word with a little room about them, in its size. */
const LINES_HIGH = 2.8;

/** A key's name in its size, in two lines where one would be printed smaller than the words beside it and the key has
 *  the height. */
function wordPrint(word: string, size: number, w: number, h: number): { size: number; lines: string[] } {
  const one = fitted(word, size, w);
  const lines = word.split(" ");
  const two = Math.min(h / LINES_HIGH, ...lines.map((l) => fitted(l, size, w)));
  return lines.length !== 2 || two < one * 1.1 ? { size: one, lines: [word] } : { size: two, lines };
}

function Word({ word, size, w, h }: { word: string; size: number; w: number; h: number }) {
  const print = wordPrint(word, size, w, h);
  if (print.lines.length === 1)
    return (
      <span className={styles.sized} style={printSize(print.size)}>
        {word}
      </span>
    );
  return (
    <span className={cn(styles.lined, styles.sized)} style={printSize(print.size)}>
      {print.lines.map((l) => (
        <span key={l}>{l}</span>
      ))}
    </span>
  );
}

/** What a key beside the display is called on it: by its phone's own guide (`Desk key`: *Desk*), else its name in the
 *  keyboard's list; null for a keyboard's key, which has its own sign. */
function named(name: string, title: string): string | null {
  if (isBoardKey(name)) return null;
  const own = title.endsWith(" key") && title !== keyInfo(name)?.title ? title.replace(/ key$/, "") : undefined;
  return own ?? keyInfo(name)?.line ?? null;
}

/** The word on a key that has no sign. */
function printed(name: string, title: string): string {
  const label = keyInfo(name)?.label ?? "";
  return named(name, title) ?? (label === "" ? title : label);
}

/** The size a word is printed on a key `w` wide, `size` at most: a little over half its size a letter. */
function fitted(word: string, size: number, w: number): number {
  if (word.length <= 1) return Math.min(18, size + 3);
  return Math.max(8, Math.min(size, (w - Math.min(10, w * 0.12)) / (word.length * 0.58)));
}

/** One size for a row of keys that belong together: what the longest of their words has room for. */
export function together(row: readonly { name: string; title: string; w: number }[], size: number): number {
  return Math.min(size, ...row.map((k) => fitted(printed(k.name, k.title), size, k.w)));
}

/** A key's print on a cap of `w × h` CSS pixels, its words `size` at most; `mark`: the phone's own sign on it, `names`:
 *  with its name where the sign says nothing (`signsNamed`); `sign`: its sign alone, as on its pill beside the phone's
 *  picture; `withChr`: the Chr key is held for it. */
export function KeyPrint({
  name,
  title,
  size,
  w,
  h,
  mark,
  names = true,
  sign = false,
  withChr = false,
}: {
  name: string;
  title: string;
  size: number;
  w: number;
  h: number;
  mark?: KeyMark | undefined;
  names?: boolean;
  sign?: boolean;
  withChr?: boolean;
}) {
  const info = keyInfo(name);
  if (mark !== undefined)
    return (
      <span className={styles.own}>
        <Signed mark={mark} name={name} title={title} w={w} h={h} names={names} />
      </span>
    );
  if (sign && info?.mark !== undefined)
    return (
      <span className={styles.own}>
        <KeySign mark={info.mark} size={Math.min(24, h - 8)} />
      </span>
    );
  if (info?.away !== undefined) {
    const { word, nth, of } = info.away;
    return (
      <>
        <span className={styles.own}>
          <Word word={word} size={size} w={w} h={h} />
        </span>
        <Nth nth={nth} of={of} />
      </>
    );
  }
  const chr = info?.withChr === undefined ? undefined : WITH_CHR[info.withChr];
  // while Chr is held for the next key, what an arrow does with it in the arrow's place
  if (withChr && chr !== undefined && info?.mark !== undefined && info.mark !== "bar")
    return (
      <span className={styles.chr}>
        <SignLines d={chr} size={Math.min(24, h * 0.6)} />
      </span>
    );
  const { shift, chr: typed } = info?.signs ?? {};
  const more = shift !== undefined || typed !== undefined || chr !== undefined;
  const own = <Own name={name} title={title} size={size} w={w} h={h} />;
  // the Chr key in the colour of what it gives
  if (!more) return <span className={name === BOARD.chr ? styles.chr : styles.own}>{own}</span>;
  // the key's own sign at the left, the one typed with Shift over the one typed with Chr at the right; on a low key the
  // two in one line
  const low = h < 30;
  const second = chr !== undefined ? <SignLines d={chr} size={12} weight={2.2} /> : typed;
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
