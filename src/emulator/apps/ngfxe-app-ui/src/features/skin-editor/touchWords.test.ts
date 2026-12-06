// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { PEN_WORDS } from "../../model/skin-edit/tools/pen";
import { POINTS_WORDS } from "../../model/skin-edit/tools/points";
import { SELECT_WORDS } from "../../model/skin-edit/tools/select";
import { placingWords } from "./HintLine";
import { touchWords } from "./touchWords";

describe("the hint's words under a finger", () => {
  it("says a click a tap, Shift and Ctrl the latches, and the fingers' own pan and pinch", () => {
    expect(touchWords(SELECT_WORDS)).toBe(
      "Select: tap to select, drag to move · Constrain + tap: add or remove · two fingers: pan · pinch: zoom",
    );
    expect(touchWords(POINTS_WORDS)).toBe(
      "Points: drag a point, handle or side · double-tap: toggle smooth, or add a point · Constrain: add to selection",
    );
    expect(touchWords(PEN_WORDS)).toBe("Pen · tap: a corner · drag: a smooth point · tap the first point: close");
    expect(touchWords("Box: drag from corner to corner · Shift: a square · Alt: from the middle")).toBe(
      "Box: drag from corner to corner · Constrain: a square",
    );
  });

  it("leaves out what only a key does, and keeps a key's name within a sentence", () => {
    expect(touchWords("Drag: bend · Shift+L: straight")).toBe("Drag: bend");
    expect(touchWords("key 4: drag to move it · double-click: its points · Alt+click: the shape below")).toBe(
      "key 4: drag to move it · double-tap: its points",
    );
    expect(touchWords(placingWords("Pen"))).toBe("Pen");
    expect(touchWords("Place a row first: Ctrl+D repeats the last outline on it")).toBe(
      "Place a row first: Ctrl+D repeats the last outline on it",
    );
  });

  it("offers Undo and Make symmetric by their buttons", () => {
    expect(touchWords("Delete key 5 · Undo: Ctrl+Z")).toBe("Delete key 5 · Undo (↶)");
    expect(touchWords("0 is not symmetric: its other side won't follow · Shift+M: make it symmetric")).toBe(
      "0 is not symmetric: its other side won't follow · Mirror ▾ › Make symmetric",
    );
    expect(touchWords("Hold Ctrl (⌘ on a Mac) while dragging to place without snapping")).toBe(
      "Turn No snap on to place without snapping",
    );
  });
});
