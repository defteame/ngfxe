// SPDX-License-Identifier: MPL-2.0
// The skin editor's undo and redo: a list of documents sharing what did not change, the first as opened. A step
// recorded with a `group` replaces the open step of that group (a drag, held nudges, a typed field) until the gesture
// ends (`close`); a gesture ending where it began, or cancelled (`discardOpen`), leaves no step. Each step keeps where
// the editor was when it began and when it was left, for undo and redo to go back there. A new step drops what lay
// ahead. At most [`HISTORY_STEPS`] steps and about [`HISTORY_PICTURE_BYTES`] of new pictures are kept.

import type { SkinDoc } from "./document";

/** The most steps kept. */
export const HISTORY_STEPS = 200;

/** About the most bytes of new pictures the steps may hold. */
export const HISTORY_PICTURE_BYTES = 20 * 1024 * 1024;

/** A document of the history and the step that made it, with the places it was made in (`P`). */
export interface Step<P = unknown> {
  readonly doc: SkinDoc;
  /** What the step did, for the undo button's title (*Move key 5*); the first's is empty. */
  readonly label: string;
  /** The gesture it belongs to, where later steps of it are taken into it. */
  readonly group: string | null;
  /** Whether later steps of its group are still taken into it. */
  readonly open: boolean;
  /** When it was last changed, milliseconds. */
  readonly at: number;
  /** Where the editor was when the step began, where it was told. */
  readonly before?: P;
  /** Where the editor was when it last left the step, where it was told. */
  readonly after?: P;
}

/** The history: its steps, the first the document as opened, and which of them is the present. */
export interface History<P = unknown> {
  readonly steps: readonly Step<P>[];
  /** The present step's index. */
  readonly index: number;
}

/** How a step is recorded: its label, its gesture's group where it has one, the time, and where the editor is. */
export interface Recorded<P = unknown> {
  readonly label: string;
  readonly group?: string;
  readonly at: number;
  readonly place?: P;
}

/** A history of the document `doc` as opened, at the time `at`. */
export function historyOf<P = unknown>(doc: SkinDoc, at: number): History<P> {
  return { steps: [{ doc, label: "", group: null, open: false, at }], index: 0 };
}

/** The present step (a history always has one). */
function presentStep<P>(h: History<P>): Step<P> {
  const s = h.steps[h.index];
  if (s === undefined) throw new Error("a history with no present step");
  return s;
}

export function present<P>(h: History<P>): SkinDoc {
  return presentStep(h).doc;
}

/** The history with its present step closed; a gesture's step that ended where it began is dropped. */
function closed<P>(h: History<P>): History<P> {
  const s = presentStep(h);
  if (!s.open) return h;
  if (h.steps[h.index - 1]?.doc === s.doc) {
    return { steps: [...h.steps.slice(0, h.index), ...h.steps.slice(h.index + 1)], index: h.index - 1 };
  }
  const steps = [...h.steps];
  steps[h.index] = { ...s, open: false };
  return { steps, index: h.index };
}

/** The history with its present step left at `place` (where it is given). */
function left<P>(h: History<P>, place: P | undefined): History<P> {
  if (place === undefined) return h;
  const steps = [...h.steps];
  steps[h.index] = { ...presentStep(h), after: place };
  return { steps, index: h.index };
}

/** The bytes of the pictures new in `b` since `a`: each file whose picture is not `a`'s. */
function newBytes(a: SkinDoc, b: SkinDoc): number {
  if (a.pictures === b.pictures) return 0;
  let n = 0;
  for (const [file, p] of b.pictures) if (a.pictures.get(file) !== p) n += p.bytes.byteLength;
  return n;
}

/** The history within its bounds (oldest steps dropped, never the present). */
function bounded<P>(h: History<P>): History<P> {
  let { steps, index } = h;
  let held = 0;
  for (let i = 1; i < steps.length; i++) {
    const [a, b] = [steps[i - 1], steps[i]];
    if (a !== undefined && b !== undefined) held += newBytes(a.doc, b.doc);
  }
  let drop = 0;
  while (index - drop > 0 && (steps.length - 1 - drop > HISTORY_STEPS || held > HISTORY_PICTURE_BYTES)) {
    const [a, b] = [steps[drop], steps[drop + 1]];
    if (a !== undefined && b !== undefined) held -= newBytes(a.doc, b.doc);
    drop++;
  }
  if (drop === 0) return h;
  steps = steps.slice(drop);
  index -= drop;
  return { steps, index };
}

/** What a nudge's group starts with (`nudge:<the selection>`): a run of nudges of one selection is one step while
 *  each comes within [`NUDGE_RUN_MS`]. */
export const NUDGE = "nudge";

/** How long after a nudge the next one is still part of its run, milliseconds. */
export const NUDGE_RUN_MS = 1000;

/** `doc` recorded as the next step, or replacing the open step of its group (its label and start kept); a nudge also
 *  replaces the previous nudge's closed step within a second. */
export function record<P>(h: History<P>, doc: SkinDoc, how: Recorded<P>): History<P> {
  const cur = presentStep(h);
  if (doc === cur.doc) return h;
  const group = how.group ?? null;
  const last = h.index === h.steps.length - 1;
  const run = group !== null && group.startsWith(NUDGE) && cur.group === group && how.at - cur.at <= NUDGE_RUN_MS;
  if (group !== null && (cur.open || run) && cur.group === group && last && h.index > 0) {
    const steps = [...h.steps];
    steps[h.index] = { ...cur, doc, at: how.at };
    return { steps, index: h.index };
  }
  const before = left(closed(h), how.place);
  const step: Step<P> = {
    doc,
    label: how.label,
    group,
    open: group !== null,
    at: how.at,
    ...(how.place === undefined ? {} : { before: how.place }),
  };
  return bounded({ steps: [...before.steps.slice(0, before.index + 1), step], index: before.index + 1 });
}

/** The open step's gesture ended: a later step is a step of its own. */
export function close<P>(h: History<P>): History<P> {
  return closed(h);
}

/** The open step's gesture cancelled: the step dropped with its change (the same history where no step is open). */
export function discardOpen<P>(h: History<P>): History<P> {
  const s = presentStep(h);
  if (!s.open || h.index === 0) return h;
  return { steps: [...h.steps.slice(0, h.index), ...h.steps.slice(h.index + 1)], index: h.index - 1 };
}

/** One step back, where there is one (a gesture open ends with it), the step undone left at `place`. */
export function undo<P>(h: History<P>, place?: P): History<P> {
  if (h.index === 0) return h;
  const c = left(closed(h), place);
  if (c.index === 0) return c;
  return { steps: c.steps, index: c.index - 1 };
}

/** One step forward again, where there is one, the step it leaves left at `place`. */
export function redo<P>(h: History<P>, place?: P): History<P> {
  if (h.index >= h.steps.length - 1) return h;
  const c = left(h, place);
  return { steps: c.steps, index: c.index + 1 };
}

/** The step an undo would take back, where there is one. */
export function undoable<P>(h: History<P>): Step<P> | undefined {
  return h.index > 0 ? h.steps[h.index] : undefined;
}

/** The step a redo would make again, where there is one. */
export function redoable<P>(h: History<P>): Step<P> | undefined {
  return h.steps[h.index + 1];
}
