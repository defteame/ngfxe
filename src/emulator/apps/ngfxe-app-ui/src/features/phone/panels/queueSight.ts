// SPDX-License-Identifier: MPL-2.0
// What the card beside the phone brings into sight, and where the keyboard's focus goes as a row leaves
// (`InstallPanel.tsx`): files a person added to others are shown and lit for a moment (the first ones are all there is to
// see), and a row that opens or asks is shown whole. A file that came from the phone is shown unless its person is at
// work in the list, whose rows never move under them. A queue that ends with something not sent shows that.

import { useCallback, useEffect, useLayoutEffect, useRef, useState, type MouseEvent, type RefObject } from "react";

import { reducedMotion } from "@ngfxe/ui-kit/env";

import type { ItemView, ReceivedFile } from "../../../core/types";
import { addedWords, cancelledWords, endedWords } from "../../../model/content/queue";
import { ended } from "../../../store/content";

/** How long a row just added stays lit. */
const LIT_MS = 2400;

const NO_ITEMS: ReadonlySet<number> = new Set();
const NO_FILES: ReadonlySet<string> = new Set();

/** The room between a heading and its rows, CSS pixels. */
const UNDER_HEAD = 4;

const rowOf = (list: HTMLElement | null, id: string | number) =>
  list?.querySelector(typeof id === "number" ? `[data-item="${String(id)}"]` : `[data-came="${CSS.escape(id)}"]`);

/** Scrolls `list` by as little as shows `row` whole, clear of its group's heading where that stays at the list's top. Of a
 *  row taller than the room its top is shown, or its `end`. */
function bring(list: HTMLElement | null, row: Element | null | undefined, end = false): void {
  if (!list || !row) return;
  const at = list.getBoundingClientRect();
  const r = row.getBoundingClientRect();
  const heading = row.closest("section")?.querySelector("[data-queue-head]");
  const stays = heading && getComputedStyle(heading).position === "sticky";
  const head = stays ? heading.getBoundingClientRect().height + UNDER_HEAD : 0;
  // the list's own foot stays free under its last row
  const foot = list.firstElementChild ? Number.parseFloat(getComputedStyle(list.firstElementChild).paddingBottom) : 0;
  const under = r.top - at.top - head;
  const over = r.bottom - at.bottom + Math.min(foot || 0, Math.max(0, at.height - head - r.height));
  const by = over > under ? (end ? over : under) : under < 0 ? under : Math.max(0, over);
  if (by !== 0) list.scrollTo({ top: list.scrollTop + by, behavior: reducedMotion() ? "auto" : "smooth" });
}

/** `--gutter` on `list`: the room its scrollbar takes from its content, as this browser keeps it (none where it floats
 *  over it). `now`: what the list comes and goes with. */
export function useGutter(list: RefObject<HTMLElement | null>, now: unknown): void {
  useLayoutEffect(() => {
    const el = list.current;
    el?.style.setProperty("--gutter", `${String(Math.max(0, el.offsetWidth - el.clientWidth))}px`);
  }, [list, now]);
}

/** Whether the browser keeps what is in sight where it is as rows come and go over it. */
const anchors = () => typeof CSS === "undefined" || CSS.supports("overflow-anchor", "auto");

/** The first row in sight of `list` and where it stands; null at its top, and where the browser sees to it itself. */
function firstInSight(list: HTMLElement | null): { row: Element; top: number } | null {
  if (list === null || list.scrollTop <= 0 || anchors()) return null;
  const { top } = list.getBoundingClientRect();
  const row = [...list.querySelectorAll("[data-queue-row]")].find((r) => r.getBoundingClientRect().bottom > top);
  return row === undefined ? null : { row, top: row.getBoundingClientRect().top };
}

/** The rows in sight stay where they are as others come and go over them, in a browser that doesn't see to it
 *  itself. The handler notes where they are as the list scrolls. */
function useStill(list: RefObject<HTMLElement | null>, items: unknown, files: unknown): () => void {
  const at = useRef<{ row: Element; top: number } | null>(null);
  useLayoutEffect(() => {
    const el = list.current;
    const was = at.current;
    if (el !== null && was !== null && el.contains(was.row)) {
      const by = was.row.getBoundingClientRect().top - was.top;
      if (by !== 0) el.scrollBy(0, by);
    }
    at.current = firstInSight(el);
  }, [list, items, files]);
  return () => {
    at.current = firstInSight(list.current);
  };
}

/** Whether what changed last (`news`) is still lit. */
function useLit(news: object | null): boolean {
  const [seen, setSeen] = useState<object | null>(null);
  useEffect(() => {
    if (news === null) return;
    const off = setTimeout(() => {
      setSeen(news);
    }, LIT_MS);
    return () => {
      clearTimeout(off);
    };
  }, [news]);
  return news !== null && seen !== news && !reducedMotion();
}

/** What the list shows of `items` and of the `files` that came as they change, by its element (`list`) and the handlers
 *  its box takes (`hands`); which rows are lit. `theirs`: the item whose step its person has; `opened`: the one whose row
 *  is open; `asked`: the file whose row asks; `low`: the file at work scrolls with the list, so its step is brought into
 *  sight. */
export function useSight({
  list,
  items,
  files,
  added,
  arrived,
  theirs,
  opened,
  asked,
  low,
}: {
  list: RefObject<HTMLDivElement | null>;
  items: readonly ItemView[];
  files: readonly ReceivedFile[];
  added: ReadonlySet<number> | null;
  arrived: ReadonlySet<string> | null;
  theirs: number | null;
  opened: string | number | null;
  asked: string | null;
  low: boolean;
}) {
  // the person is in the list: the pointer over it, or it stands where they moved it
  const over = useRef(false);
  const moved = useRef(false);
  const still = useStill(list, items, files);
  // to others that were there: the first files are all there is to see, from the first of them
  const joined = added !== null && items.length > added.size ? added : null;
  useEffect(() => {
    if (joined === null) return;
    moved.current = false;
    bring(list.current, rowOf(list.current, Math.max(...joined)));
  }, [joined, list]);
  useEffect(() => {
    if (opened !== null) bring(list.current, rowOf(list.current, opened), true);
  }, [opened, list]);
  useEffect(() => {
    if (asked !== null) bring(list.current, rowOf(list.current, asked), true);
  }, [asked, list]);
  useEffect(() => {
    const el = list.current;
    const last = arrived === null ? undefined : [...arrived].at(-1);
    if (el === null || last === undefined) return;
    const focus = document.activeElement;
    const keyed = focus !== null && el.contains(focus) && focus.matches(":focus-visible");
    if (over.current || keyed || (moved.current && el.scrollTop > 0)) return;
    bring(el, rowOf(el, last));
  }, [arrived, list]);
  // the queue at its end: what did not go stands at the list's top
  const going = items.some((i) => !ended(i));
  const failed = items.some((i) => i.stage.stage === "refused");
  const went = useRef(false);
  useEffect(() => {
    if (went.current && !going && failed) list.current?.scrollTo({ top: 0 });
    went.current = going;
  }, [going, failed, list]);
  useEffect(() => {
    const el = list.current;
    const row = low && theirs !== null ? rowOf(el, theirs) : null;
    if (!el || !row) return;
    // the step before the file's name, where there isn't room for both
    bring(el, row.clientHeight > el.clientHeight ? (row.querySelector("[data-standing]") ?? row) : row);
  }, [low, theirs, list]);
  const litItems = useLit(joined);
  const litCame = useLit(arrived !== null && files.length + items.length > arrived.size ? arrived : null);
  const move = () => {
    moved.current = true;
  };
  return {
    lit: litItems && joined !== null ? joined : NO_ITEMS,
    litCame: litCame && arrived !== null ? arrived : NO_FILES,
    hands: {
      onPointerEnter: (e: { pointerType: string }) => {
        over.current = e.pointerType !== "touch";
      },
      onPointerLeave: () => {
        over.current = false;
      },
      onScroll: still,
      onWheel: move,
      onTouchMove: move,
      // a press on its scrollbar, a key
      onPointerDown: move,
      onKeyDown: move,
    },
  };
}

/** How long after the change a screen reader is told of it: a card that has just opened is there by then. */
const SAY_MS = 100;

/** What a screen reader is told of the queue: how many files were added, how each ended, how many were taken back. */
export function useQueueSaid(items: readonly ItemView[], added: ReadonlySet<number> | null): string {
  const [said, setSaid] = useState("");
  const waiting = useRef(new Set<ReturnType<typeof setTimeout>>());
  const say = useCallback((words: string) => {
    const at = setTimeout(() => {
      waiting.current.delete(at);
      setSaid(words);
    }, SAY_MS);
    waiting.current.add(at);
  }, []);
  // nothing is said once the card has gone
  useEffect(() => {
    const left = waiting.current;
    return () => {
      for (const at of left) clearTimeout(at);
      left.clear();
    };
  }, []);
  useEffect(() => {
    if (added !== null) say(addedWords(added.size));
  }, [added, say]);
  const going = useRef<ReadonlySet<number>>(new Set());
  useEffect(() => {
    const over = items.filter((i) => ended(i) && going.current.has(i.id));
    const left = [...going.current].filter((id) => !items.some((i) => i.id === id)).length;
    going.current = new Set(items.filter((i) => !ended(i)).map((i) => i.id));
    const words = [over.length > 0 ? endedWords(over) : "", left > 0 ? cancelledWords(left) : ""];
    if (over.length + left > 0) say(words.filter(Boolean).join(" "));
  }, [items, say]);
  return said;
}

/** The × of a file that came, and what it asks first. */
const CAME_X = "[data-keep-came], [data-clear-came]";
/** The buttons that go once they are pressed, or are off for a while, each with what has their place: in the same row, else
 *  in the next one; null, a button of the card's head. */
const GOING: readonly (readonly [string, string | null])[] = [
  ["[data-save-came]", "[data-save-came]"],
  ["[data-clear-came], [data-keep-came], [data-delete-came]", CAME_X],
  ["[data-cancel-item]", "[data-cancel-item]"],
  ["[data-clear-item]", "[data-clear-item]"],
  ["[data-send-again]", "[data-send-again]"],
  ["[data-save-all-came], [data-cancel-all], [data-clear-group]", null],
];

/** A button of the list pressed with the keyboard goes with its row, or is off while its file is saved: the focus goes to
 *  what has its place, else to a button of the card's head. `now`, `asked`: what changes as rows and their buttons go;
 *  `busy`: a save is under way. The box's click handler returned. */
export function useKeptFocus(box: RefObject<HTMLElement | null>, now: unknown, busy: boolean, asked: string | null) {
  const pressed = useRef<{ row: number; next: string | null } | null>(null);
  useEffect(() => {
    const at = pressed.current;
    if (at === null || busy) return;
    if (document.activeElement !== document.body) return;
    pressed.current = null;
    const { next } = at;
    const rows = [...(box.current?.querySelectorAll("[data-queue-row]") ?? [])];
    const having = next === null ? [] : rows.filter((r) => r.querySelector(next) !== null);
    const row = having.find((r) => rows.indexOf(r) >= at.row) ?? having.at(-1);
    const button = next === null ? null : row?.querySelector<HTMLElement>(next);
    (button ?? box.current?.querySelector<HTMLElement>("header button"))?.focus();
  }, [box, now, busy, asked]);
  return useCallback(
    (e: MouseEvent) => {
      const target = e.target as Element;
      const goes = e.detail === 0 ? GOING.find(([sel]) => target.closest(sel) !== null) : undefined;
      if (goes === undefined) {
        pressed.current = null;
        return;
      }
      const row = target.closest("[data-queue-row]");
      const rows = [...(box.current?.querySelectorAll("[data-queue-row]") ?? [])];
      pressed.current = { row: row === null ? 0 : rows.indexOf(row), next: goes[1] };
    },
    [box],
  );
}
