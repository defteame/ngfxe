// SPDX-License-Identifier: MPL-2.0
// The timeline's layout: each row's card at its date on a year axis, in a lane per group of the list's first grouping.
//
// **A date shows only the precision it was recorded with**: a card stands at the date's first day and its bar spans
// the date (a day, a quarter, a year), so a year never reads as 1 January.
//
// **The lineage**: an arrow to the phone that followed, where `spec.predecessor` or `spec.successor` names it by
// designator and both are on the axis; drawn once, whichever end names the other.

import { type PartialDate, parsePartialDate } from "./dates.ts";
import { str, strs } from "./facts.ts";
import { membersOf } from "./fold.ts";
import type { Group } from "./list.ts";
import { type Row, cellOf, isProduct, nameOf } from "./wire.ts";

/** The zoom's steps, pixels a year. */
export const ZOOMS: readonly number[] = [60, 90, 130, 190, 280, 420, 640];
/** The step a timeline opens at: 130 px a year. */
export const DEFAULT_ZOOM = 2;
/** From this step the axis also marks the quarters. */
export const QUARTERS_FROM = 280;

const DAYS_PER_YEAR = 365.2425;

/** The sizes a layout places by, in pixels. */
export interface Geometry {
  cardW: number;
  cardH: number;
  /** A lane's line: a card and the room under it. */
  row: number;
  /** A lane's padding above and below its lines. */
  lanePad: number;
  /** Where the axis starts (after the lanes' labels). */
  left: number;
  /** The axis's head over the lanes. */
  head: number;
  perYear: number;
}

export interface Placed {
  row: Row;
  date: PartialDate;
  /** The date as recorded. */
  text: string;
  x: number;
  /** The width of the date's span. */
  span: number;
  /** The lane's line it stands on. */
  line: number;
}

export interface Lane {
  /** Its group's path; empty for the one lane of an ungrouped list. */
  key: string;
  label: string;
  /** The product types its cards stand for. */
  count: number;
  items: Placed[];
  top: number;
  height: number;
}

/** A lineage arrow from a card to its successor's, an SVG path. */
export interface Arrow {
  key: string;
  d: string;
  words: string;
}

export interface TimelineLayout {
  from: number;
  to: number;
  lanes: Lane[];
  arrows: Arrow[];
  width: number;
  height: number;
  /** The product types placed on the axis. */
  placedTypes: number;
}

const dateOf = (row: Row, axis: string): { text: string; date: PartialDate } | null => {
  const text = str(cellOf(row, axis));
  const date = text === null ? null : parsePartialDate(text);
  return text === null || date === null ? null : { text, date };
};

/** The years the rows' dates span on `axis` (0 when none has one). */
export function yearSpan(rows: readonly Row[], axis: string): number {
  let first = Infinity;
  let last = -Infinity;
  for (const row of rows) {
    const d = dateOf(row, axis);
    if (d === null) continue;
    first = Math.min(first, d.date.year);
    last = Math.max(last, d.date.year + 1);
  }
  return last > first ? last - first : 0;
}

/** The zoom a timeline opens at in `room` pixels: the usual one, or a step out where only that shows every card. */
export function openingZoom(span: number, room: number, left: number, cardW: number): number {
  const fits = (z: number) => left + span * (ZOOMS[z] ?? 130) + cardW + 24 <= room;
  return room === 0 || fits(DEFAULT_ZOOM) || !fits(DEFAULT_ZOOM - 1) ? DEFAULT_ZOOM : DEFAULT_ZOOM - 1;
}

/** The axis's marks: a tick a year, and the quarters' at the larger zooms. */
export function axisTicks(from: number, to: number, perYear: number): { years: number[]; quarters: boolean } {
  const years: number[] = [];
  for (let y = from; y <= to; y++) years.push(y);
  return { years, quarters: perYear >= QUARTERS_FROM };
}

/** The rows placed on `axis`, in lanes of `groups`' first level; null when none has a date there. */
export function layoutTimeline(
  rows: readonly Row[],
  groups: readonly Group[] | null,
  axis: string,
  g: Geometry,
  rowById: ReadonlyMap<string, Row>,
): TimelineLayout | null {
  const dated = (list: readonly Row[]) =>
    list
      .map((row) => ({ row, d: dateOf(row, axis) }))
      .filter((x): x is { row: Row; d: { text: string; date: PartialDate } } => x.d !== null)
      .map(({ row, d }) => ({ row, ...d }))
      .sort((a, b) => a.date.start - b.date.start || b.date.end - a.date.end);
  const all = dated(rows);
  const first = all[0];
  if (first === undefined) return null;
  const from = first.date.year;
  const to = Math.max(...all.map((d) => d.date.year)) + 1;
  const origin = Math.round(Date.UTC(from, 0, 1) / 86_400_000);
  const x = (day: number) => ((day - origin) / DAYS_PER_YEAR) * g.perYear;

  const lanes: Lane[] = [];
  let top = 0;
  const sources =
    groups === null
      ? [{ key: "", label: "", rows }]
      : groups.map((gr) => ({ key: gr.path, label: gr.label, rows: gr.rows }));
  for (const source of sources) {
    const items: Placed[] = [];
    // each card on the first line where it overlaps no earlier card
    const ends: number[] = [];
    for (const d of dated(source.rows)) {
      const at = x(d.date.start);
      let line = ends.findIndex((end) => end + 6 <= at);
      if (line < 0) line = ends.length;
      ends[line] = at + g.cardW;
      items.push({ ...d, x: at, span: Math.max(2, x(d.date.end) - at), line });
    }
    if (items.length === 0 && groups !== null) continue;
    const height = Math.max(1, ends.length) * g.row + 2 * g.lanePad;
    const count = items.reduce((n, p) => n + membersOf(p.row).length, 0);
    lanes.push({ key: source.key, label: source.label, count, items, top, height });
    top += height;
  }

  return {
    from,
    to,
    lanes,
    arrows: lineage(lanes, g, rowById),
    width: (to - from) * g.perYear + g.cardW,
    height: top,
    placedTypes: all.reduce((n, d) => n + membersOf(d.row).length, 0),
  };
}

/** The lineage's arrows between the placed cards. */
function lineage(lanes: readonly Lane[], g: Geometry, rowById: ReadonlyMap<string, Row>): Arrow[] {
  type Card = { lane: Lane; p: Placed };
  // every product type a card stands for (its model's, shown or not) maps to that card
  const cardOf = new Map<string, Card>();
  for (const lane of lanes) {
    for (const p of lane.items) {
      for (const id of [...(isProduct(p.row) ? p.row.types : []), ...membersOf(p.row)])
        if (!cardOf.has(id)) cardOf.set(id, { lane, p });
    }
  }
  const box = (c: Card) => {
    const left = g.left + c.p.x;
    const y = g.head + c.lane.top + g.lanePad + c.p.line * g.row;
    return { x: left, y, right: left + g.cardW, bottom: y + g.cardH, middle: y + g.cardH / 2 };
  };
  // a curve from edge to edge for cards apart in time; else an elbow from the first card's lower (or upper) edge
  const way = (a: Card, b: Card): string => {
    const from = box(a);
    const to = box(b);
    const tx = to.x - 2;
    if (to.x >= from.right + 12) {
      const dx = Math.max(24, (to.x - from.right) / 2);
      return `M ${from.right} ${from.middle} C ${from.right + dx} ${from.middle}, ${tx - dx} ${to.middle}, ${tx} ${to.middle}`;
    }
    const fx = Math.max(from.x + 8, Math.min(from.x + 24, to.x - 16));
    const fy = to.middle >= from.middle ? from.bottom : from.y;
    return `M ${fx} ${fy} Q ${fx} ${to.middle}, ${tx} ${to.middle}`;
  };
  const arrows: Arrow[] = [];
  const seen = new Set<string>();
  const link = (a: Card | undefined, b: Card | undefined) => {
    if (a === undefined || b === undefined || a.p === b.p) return;
    const key = `${a.p.row.id}>${b.p.row.id}`;
    if (seen.has(key)) return;
    seen.add(key);
    arrows.push({ key, d: way(a, b), words: `the ${nameOf(b.p.row)} followed the ${nameOf(a.p.row)}` });
  };
  for (const lane of lanes) {
    for (const p of lane.items) {
      const here = { lane, p };
      const types = isProduct(p.row) ? p.row.types : [];
      for (const id of types.length > 0 ? types : [p.row.id]) {
        const r = rowById.get(id);
        if (r === undefined) continue;
        for (const before of strs(cellOf(r, "predecessor"))) link(cardOf.get(before), here);
        for (const after of strs(cellOf(r, "successor"))) link(here, cardOf.get(after));
      }
    }
  }
  return arrows;
}
