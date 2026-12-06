// SPDX-License-Identifier: MPL-2.0
// The skin editor's undo and redo: a step a change, a gesture one step (none where it was given up or came back to
// where it began), redo until a new step, each step's place kept beside it, bounded.

import { describe, expect, it } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { docOf, type NewPicture, type SkinDoc } from "./document";
import {
  close,
  discardOpen,
  HISTORY_PICTURE_BYTES,
  HISTORY_STEPS,
  historyOf,
  present,
  record,
  redo,
  redoable,
  undo,
  undoable,
  type History,
} from "./history";

/** A document like `d` with its title `title` (a change the history can tell apart). */
const titled = (d: SkinDoc, title: string): SkinDoc => ({ ...d, manifest: { ...d.manifest, title } });

/** A document like `d` with a new picture of `n` bytes under `file`. */
const withPicture = (d: SkinDoc, file: string, n: number): SkinDoc => {
  const p: NewPicture = { bytes: new Uint8Array(n), format: "png", size: [1, 1] };
  return { ...d, pictures: new Map([...d.pictures, [file, p]]) };
};

const titles = (h: History) => h.steps.map((s) => s.doc.manifest.title);

describe("the skin editor's history", () => {
  it("starts at the document as opened, with nothing to undo or redo", () => {
    const d = docOf(testPackage());
    const h = historyOf(d, 1000);
    expect(present(h)).toBe(d);
    expect(h.steps).toHaveLength(1);
    expect([undoable(h), redoable(h)]).toEqual([undefined, undefined]);
    expect(undo(h)).toBe(h);
    expect(redo(h)).toBe(h);
  });

  it("records a step a change, undoes and redoes them, and drops what lay ahead at a new step", () => {
    const d0 = docOf(testPackage());
    const d1 = titled(d0, "one");
    const d2 = titled(d1, "two");
    let h = record(historyOf(d0, 0), d1, { label: "Rename", at: 1 });
    h = record(h, d2, { label: "Rename again", at: 2 });
    expect(present(h)).toBe(d2);
    expect(undoable(h)?.label).toBe("Rename again");
    h = undo(h);
    expect(present(h)).toBe(d1);
    expect(redoable(h)?.label).toBe("Rename again");
    h = undo(h);
    expect(present(h)).toBe(d0);
    expect(undoable(h)).toBeUndefined();
    h = redo(h);
    expect(present(h)).toBe(d1);
    // a new step here: the step undone is gone, nothing to redo
    const d3 = titled(d1, "three");
    h = record(h, d3, { label: "Rename otherwise", at: 3 });
    expect(titles(h)).toEqual(["A test fold", "one", "three"]);
    expect(redoable(h)).toBeUndefined();
    // the same document again: no step
    expect(record(h, d3, { label: "Nothing", at: 4 })).toBe(h);
  });

  it("takes a gesture's changes into one step until it is closed or another gesture's step comes", () => {
    const d0 = docOf(testPackage());
    let h = historyOf(d0, 0);
    // a drag: three moves, one step, its first label kept
    for (const [i, t] of ["a", "ab", "abc"].entries()) {
      h = record(h, titled(present(h), t), { label: `Drag ${t}`, group: "drag", at: i });
    }
    expect(titles(h)).toEqual(["A test fold", "abc"]);
    expect(undoable(h)?.label).toBe("Drag a");
    // closed: the next of the same group is a step of its own
    h = close(h);
    h = record(h, titled(present(h), "abcd"), { label: "Drag d", group: "drag", at: 5 });
    expect(titles(h)).toEqual(["A test fold", "abc", "abcd"]);
    // another group's step ends the open one
    h = record(h, titled(present(h), "typed"), { label: "Type", group: "field", at: 6 });
    h = record(h, titled(present(h), "drag again"), { label: "Drag e", group: "drag", at: 7 });
    expect(titles(h)).toEqual(["A test fold", "abc", "abcd", "typed", "drag again"]);
    // a step of no group is never taken into one, nor takes one
    h = record(h, titled(present(h), "plain"), { label: "Plain", at: 8 });
    h = record(h, titled(present(h), "plain 2"), { label: "Plain 2", at: 9 });
    expect(titles(h).slice(-2)).toEqual(["plain", "plain 2"]);
    // an undo ends the gesture too: a step after it is its own
    h = record(h, titled(present(h), "g1"), { label: "G", group: "g", at: 10 });
    h = redo(undo(h));
    h = record(h, titled(present(h), "g2"), { label: "G", group: "g", at: 11 });
    expect(titles(h).slice(-2)).toEqual(["g1", "g2"]);
    expect(close(close(h))).toEqual(close(h));
  });

  it("undo gives back the selection and the view its step began with", () => {
    // where the editor was (its selection and view, the session's own): what a step keeps beside its document
    const d0 = docOf(testPackage());
    let h = historyOf<string>(d0, 0);
    h = record(h, titled(d0, "a"), { label: "Drag", group: "drag", at: 1, place: "key 1 on the front" });
    // the gesture's later changes keep the place it began at
    h = record(h, titled(d0, "ab"), { label: "Drag", group: "drag", at: 2, place: "key 1 elsewhere" });
    h = close(h);
    // undone from where the person is now: the step undone gives back where it began, and keeps where it was left
    h = undo(h, "nothing selected on the back");
    expect(redoable(h)?.before).toBe("key 1 on the front");
    expect(redoable(h)?.after).toBe("nothing selected on the back");
    // redone: where it was left
    h = redo(h, "anything");
    expect(undoable(h)?.after).toBe("nothing selected on the back");
    // a new step: the step before it left where the new one began
    h = record(h, titled(present(h), "c"), { label: "Type", at: 3, place: "the title typed" });
    expect(h.steps[h.index - 1]?.after).toBe("the title typed");
    expect(undoable(h)?.before).toBe("the title typed");
  });

  it("drops a gesture's open step when it is given up, and one that ended where it began", () => {
    const d0 = docOf(testPackage());
    let h = record(historyOf(d0, 0), titled(d0, "one"), { label: "Rename", at: 1 });
    const kept = h;
    h = record(h, titled(present(h), "drag"), { label: "Drag", group: "drag", at: 2 });
    h = record(h, titled(present(h), "drag more"), { label: "Drag", group: "drag", at: 3 });
    // given up: the open step gone, what it changed with it, nothing to redo
    h = discardOpen(h);
    expect(titles(h)).toEqual(["A test fold", "one"]);
    expect(present(h)).toBe(present(kept));
    expect(redoable(h)).toBeUndefined();
    // a closed step is not a gesture's to give up
    expect(discardOpen(kept)).toBe(kept);
    // a drag back to where it began: closed, it leaves no step
    h = record(h, titled(present(h), "away"), { label: "Drag", group: "drag", at: 4 });
    h = record(h, present(kept), { label: "Drag", group: "drag", at: 5 });
    h = close(h);
    expect(titles(h)).toEqual(["A test fold", "one"]);
    expect(undoable(h)?.label).toBe("Rename");
  });

  it("keeps at most its steps' number, the oldest dropped", () => {
    let h = historyOf(docOf(testPackage()), 0);
    for (let i = 1; i <= HISTORY_STEPS + 5; i++) h = record(h, titled(present(h), `t${i}`), { label: `${i}`, at: i });
    expect(h.steps).toHaveLength(HISTORY_STEPS + 1);
    expect(titles(h)[0]).toBe("t5");
    expect(present(h).manifest.title).toBe(`t${HISTORY_STEPS + 5}`);
    let undone = 0;
    while (undoable(h)) {
      h = undo(h);
      undone++;
    }
    expect(undone).toBe(HISTORY_STEPS);
  });

  it("keeps about its bytes of new pictures at most, the oldest steps dropped", () => {
    const mb = 1024 * 1024;
    let h = historyOf(docOf(testPackage()), 0);
    for (let i = 1; i <= 5; i++) h = record(h, withPicture(present(h), `p${i}.png`, 6 * mb), { label: `${i}`, at: i });
    // each step's new picture counts once; 5 × 6 MB past 20 MB: the two oldest steps go
    const held = h.steps.slice(1).length * 6 * mb;
    expect(held).toBeLessThanOrEqual(HISTORY_PICTURE_BYTES);
    expect(h.steps).toHaveLength(4);
    expect([...present(h).pictures.keys()]).toEqual(["p1.png", "p2.png", "p3.png", "p4.png", "p5.png"]);
    // a step that keeps the pictures it had holds nothing new
    for (let i = 6; i <= 30; i++) h = record(h, titled(present(h), `t${i}`), { label: `${i}`, at: i });
    expect(h.steps.length).toBeGreaterThan(20);
  });

  it("takes a run of nudges of one selection as one step, while each comes within a second of the last", () => {
    const d = docOf(testPackage());
    const nudge = "nudge:key:0";
    let h = historyOf(d, 1000);
    // each nudge's step is closed as its key is let go
    h = close(record(h, titled(d, "a"), { label: "nudge key 1", group: nudge, at: 2000 }));
    h = close(record(h, titled(d, "b"), { label: "nudge key 1", group: nudge, at: 2600 }));
    h = close(record(h, titled(d, "c"), { label: "nudge key 1", group: nudge, at: 3500 }));
    expect(titles(h)).toEqual(["A test fold", "c"]);
    // more than a second later, a step of its own; another selection's, too
    h = close(record(h, titled(d, "d"), { label: "nudge key 1", group: nudge, at: 4600 }));
    h = close(record(h, titled(d, "e"), { label: "nudge key 2", group: "nudge:key:1", at: 4700 }));
    expect(titles(h)).toEqual(["A test fold", "c", "d", "e"]);
    // a drag's group is not a nudge's: closed, its next step is its own
    h = close(record(h, titled(d, "f"), { label: "move key 1", group: "drag", at: 4800 }));
    h = close(record(h, titled(d, "g"), { label: "move key 1", group: "drag", at: 4900 }));
    expect(titles(h).slice(-2)).toEqual(["f", "g"]);
  });
});
