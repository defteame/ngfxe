// SPDX-License-Identifier: MPL-2.0
// The one place where the page says what it has to say of the phone (`./StageNote.tsx`), whatever phone it is and
// whatever it does: a line at the stage's foot, over the bar on a phone's window, under the phone on a larger one. The
// phone gives it room for as long as it stands, but not for every word (`NoteRoom`). Without a word in it, it has no
// room, whatever ended the last one.

import { createContext, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { useRail } from "../../../shared/layout/rail";
import { useDrawnHeight } from "./drawnHeight";
import type { StageBars } from "./StageArea";
import styles from "./NoteStrip.module.css";

/** The strip as drawn; null before that, and where a view keeps what it says out of it. */
export const NoteStripContext = createContext<HTMLElement | null>(null);

/** Whether what the strip says has the room that the phone gives it, and is seen (`StripSeen`). */
export const NoteSeenContext = createContext(true);

/** The strip where the page has it (`children`), unseen until its height is known and the phone has made the room that
 *  it gives it: it would lie over keys that are being pressed, and take the next press. */
export function StripSeen({ seen, children }: { seen: boolean; children: ReactNode }) {
  return <div className={cn("contents", !seen && "invisible")}>{children}</div>;
}

/** What the phone gives a note: nothing where it goes by itself in a moment or at the next tap (`none`: no display and
 *  no key moves for that); its room only where it would lie on a key or a display (`clear`: what the phone wants, said
 *  for a few seconds after a press of its keys); or its room for as long as it stands (`all`). */
export type NoteRoom = "none" | "clear" | "all";

/** What a note is about; of several the first of these is seen (`./NoteStrip.module.css`). */
const RANKS = ["phone", "media", "restart", "sound", "turn"] as const;
export type NoteRank = (typeof RANKS)[number];

export interface NoteStrip {
  place: HTMLElement | null;
  /** How high it is as drawn at the stage's foot, CSS pixels. */
  height: number;
  /** The most that any note in it is given. */
  gives: NoteRoom;
  strip: ReactNode;
}

/** The room the strip leaves in its corner for the hidden bars' tab (`../shell/BarCorner.tsx`), by where they stand. */
const BESIDE_TAB = { foot: "pr-11", left: "pl-6", right: "" } as const;

/** The most that any note in `place` is given (`data-gives`; without it all of its room). */
function useGives(place: HTMLElement | null): NoteRoom {
  const [gives, setGives] = useState<NoteRoom>("all");
  useLayoutEffect(() => {
    if (place === null) return;
    const read = () => {
      const asked = new Set([...place.children].map((n) => n.getAttribute("data-gives")));
      setGives(asked.size === 0 || asked.has(null) ? "all" : asked.has("clear") ? "clear" : "none");
    };
    read();
    const seen = new MutationObserver(read);
    seen.observe(place, { childList: true });
    return () => {
      seen.disconnect();
    };
  }, [place]);
  return gives;
}

/** Whether a note of `rank` stands unseen under one that goes before it. */
export function useOutranked(rank: NoteRank): boolean {
  const place = useContext(NoteStripContext);
  const [under, setUnder] = useState(false);
  useLayoutEffect(() => {
    if (place === null) return;
    const before: readonly string[] = RANKS.slice(0, RANKS.indexOf(rank));
    const read = () => {
      setUnder([...place.children].some((n) => before.includes(n.getAttribute("data-rank") ?? "")));
    };
    read();
    const seen = new MutationObserver(read);
    seen.observe(place, { childList: true });
    return () => {
      seen.disconnect();
    };
  }, [place, rank]);
  return under;
}

/** The stage's strip, clear of the bars as they stand. */
export function useNoteStrip({ shown }: StageBars): NoteStrip {
  const box = useRef<HTMLDivElement | null>(null);
  const [place, setPlace] = useState<HTMLElement | null>(null);
  const rail = useRail();
  const height = useDrawnHeight(box, true, place);
  const gives = useGives(place);
  const beside = shown ? "" : BESIDE_TAB[rail ?? "foot"];
  const strip = useMemo(
    () => (
      <div
        ref={(el) => {
          box.current = el;
          setPlace(el);
        }}
        className={cn(
          "absolute inset-x-0 bottom-0 z-(--z-raised) bg-popover text-popover-foreground hairline-t",
          styles.strip,
          beside,
        )}
        // nothing of it is the phone's
        onPointerDown={(e) => {
          e.stopPropagation();
        }}
        data-note-strip=""
        data-toast-clear=""
      />
    ),
    [beside],
  );
  return { place, height, gives, strip };
}
