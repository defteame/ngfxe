// SPDX-License-Identifier: MPL-2.0
// The running phone's log as the Logs section shows it: each line once, with how often and when last it came (a line
// repeated with another value, `./lines.ts`'s groups, counted under the first of its kind), each marked a person's or a
// developer's; and every line as it came, for Copy and Save.
//
// Cheap at any rate: a line costs a map look-up and a count (the store tells the view once a frame, `flush`). The book
// keeps at most ENTRIES_KEPT different lines (the least recently seen dropped first, counted; the developer's while they
// are over half of it, so a flood of them takes no person's line with it) and RAW_KEPT raw lines (the oldest dropped
// first, counted).

import { groupOf, isDevLine } from "./lines";

/** How many different lines the book keeps (the view shows every one). */
export const ENTRIES_KEPT = 500;
/** How many a full book drops at once (the least recently seen): a few, so a full book sorts rarely. */
const EVICT_AT_ONCE = 50;
/** How many raw lines the book keeps for Copy and Save. */
export const RAW_KEPT = 20_000;
/** How many different values a group lists (the rest counted). */
export const VALUES_KEPT = 32;

/** A line as the view shows it: the first of its kind, and how often it came. */
export interface LogEntry {
  /** Its place in the log, the order lines first came in (a row's key). */
  readonly id: number;
  readonly text: string;
  readonly dev: boolean;
  /** How many lines it stands for, itself included. */
  count: number;
  /** The page's clock at the latest of them, ms. */
  last: number;
  /** A group's values with their counts, in arrival order, at most VALUES_KEPT; null for a line kept with its identical
   *  lines alone. */
  readonly values: Map<string, number> | null;
  /** The group's lines whose value is not among `values`. */
  otherValues: number;
  /** Counts its changes: a row is drawn again when it moved. */
  rev: number;
  /** The book's line count at its latest (the least recently seen are dropped first). */
  seen: number;
}

/** Whether an entry is a group whose lines differ (else one text, counted). */
export function varies(e: LogEntry): boolean {
  return e.values !== null && (e.values.size > 1 || e.otherValues > 0);
}

export class LogBook {
  private byKey = new Map<string, LogEntry>();
  private list: LogEntry[] = [];
  private nextId = 0;
  private raw: string[] = [];
  private rawAt = 0;
  private dirty = false;
  private ver = 0;
  private readonly listeners = new Set<() => void>();
  lines = 0;
  devLines = 0;
  /** Lines whose entry a full book dropped, and how many of them a developer's. */
  dropped = 0;
  droppedDev = 0;

  /** Takes a line in at the page's clock `now` (ms). */
  add(line: string, now: number): void {
    this.lines++;
    this.keepRaw(line);
    const g = groupOf(line);
    const key = g ? `g\u0000${g.key}` : `t\u0000${line}`;
    let e = this.byKey.get(key);
    if (e === undefined) {
      e = {
        id: this.nextId++,
        text: line,
        dev: g !== null || isDevLine(line),
        count: 0,
        last: now,
        values: g ? new Map() : null,
        otherValues: 0,
        rev: 0,
        // the newest: never among those a full book drops
        seen: this.lines,
      };
      this.byKey.set(key, e);
      this.list.push(e);
      if (this.list.length > ENTRIES_KEPT) this.evict();
    }
    e.count++;
    e.last = now;
    e.rev++;
    e.seen = this.lines;
    if (g && e.values) {
      const n = e.values.get(g.value);
      if (n !== undefined) e.values.set(g.value, n + 1);
      else if (e.values.size < VALUES_KEPT) e.values.set(g.value, 1);
      else e.otherValues++;
    }
    if (e.dev) this.devLines++;
    this.dirty = true;
  }

  /** Tells the view what came since the last flush, if anything (the store's, once a frame). */
  flush(): void {
    if (!this.dirty) return;
    this.dirty = false;
    this.ver++;
    for (const f of this.listeners) f();
  }

  /** Forgets everything (a new session) and tells the view. */
  clear(): void {
    this.byKey.clear();
    this.list = [];
    this.raw = [];
    this.rawAt = 0;
    this.lines = 0;
    this.devLines = 0;
    this.dropped = 0;
    this.droppedDev = 0;
    this.dirty = true;
    this.flush();
  }

  /** A view's listener, told at each flush; returns its end. */
  subscribe = (f: () => void): (() => void) => {
    this.listeners.add(f);
    return () => {
      this.listeners.delete(f);
    };
  };

  /** Changes at each flush that moved the book (the view's snapshot). */
  version = (): number => this.ver;

  /** The kept lines, each the first of its kind, in the order they first came. */
  entries(): readonly LogEntry[] {
    return this.list;
  }

  /** The raw lines kept, in order, developer lines too, none collapsed (Copy and Save). */
  rawLines(): string[] {
    return this.raw.length < RAW_KEPT
      ? this.raw.slice()
      : [...this.raw.slice(this.rawAt), ...this.raw.slice(0, this.rawAt)];
  }

  rawKept(): number {
    return this.raw.length;
  }

  /** How many lines came before the oldest raw line kept. */
  rawLost(): number {
    return this.lines - this.raw.length;
  }

  private keepRaw(line: string): void {
    if (this.raw.length < RAW_KEPT) {
      this.raw.push(line);
      return;
    }
    this.raw[this.rawAt] = line;
    this.rawAt = (this.rawAt + 1) % RAW_KEPT;
  }

  /** Drops the EVICT_AT_ONCE least recently seen entries, counted: the developer's while they are over half the book. */
  private evict(): void {
    const devs = this.list.filter((e) => e.dev);
    const from = devs.length > ENTRIES_KEPT / 2 ? devs : [...this.list];
    const old = from.sort((a, b) => a.seen - b.seen).slice(0, EVICT_AT_ONCE);
    const gone = new Set(old);
    for (const e of old) {
      this.dropped += e.count;
      if (e.dev) this.droppedDev += e.count;
    }
    for (const [k, e] of this.byKey) if (gone.has(e)) this.byKey.delete(k);
    this.list = this.list.filter((e) => !gone.has(e));
  }
}
