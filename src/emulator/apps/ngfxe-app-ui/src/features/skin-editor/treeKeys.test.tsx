// SPDX-License-Identifier: MPL-2.0
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { treeKeyDown, type TreeKeys } from "./treeKeys";

/** A tree of a list row (open or not) with two rows under it, then a row of its own; its keys through `keys`. */
function tree(open: boolean, keys: Partial<TreeKeys> = {}) {
  const reached = vi.fn<TreeKeys["reached"]>();
  const opened = vi.fn<TreeKeys["open"]>();
  render(
    <ul
      role="tree"
      onKeyDown={(e) => {
        treeKeyDown(e, { reached, open: opened, own: () => false, ...keys });
      }}
    >
      <li role="treeitem" aria-level={1} aria-expanded={open} aria-selected={false} tabIndex={-1} data-node="list">
        Keys
      </li>
      <li role="treeitem" aria-level={2} aria-selected={false} tabIndex={-1} data-node="a">
        A
      </li>
      <li role="treeitem" aria-level={2} aria-selected={false} tabIndex={-1} data-node="b">
        B
      </li>
      <li role="treeitem" aria-level={1} aria-selected={false} tabIndex={-1} data-node="frame">
        Frame
      </li>
    </ul>,
  );
  const row = (name: string) => screen.getByRole("treeitem", { name });
  return { reached, opened, row };
}

describe("a tree's keys", () => {
  it("go up and down, home and end, each row reached focused and handed on", () => {
    const { reached, row } = tree(true);
    row("A").focus();
    fireEvent.keyDown(row("A"), { key: "ArrowDown" });
    expect(row("B")).toHaveFocus();
    fireEvent.keyDown(row("B"), { key: "End" });
    expect(row("Frame")).toHaveFocus();
    fireEvent.keyDown(row("Frame"), { key: "Home" });
    expect(row("Keys")).toHaveFocus();
    // past the first row: nothing reached again
    fireEvent.keyDown(row("Keys"), { key: "ArrowUp" });
    expect(reached.mock.calls.map(([r]) => r.dataset.node)).toEqual(["b", "frame", "list"]);
  });

  it("go to the parent on Left, reaching it as any row, and fold or open a row of rows", () => {
    const { reached, opened, row } = tree(true);
    row("B").focus();
    fireEvent.keyDown(row("B"), { key: "ArrowLeft" });
    expect(row("Keys")).toHaveFocus();
    expect(reached.mock.calls.map(([r]) => r.dataset.node)).toEqual(["list"]);
    fireEvent.keyDown(row("Keys"), { key: "ArrowLeft" });
    expect(opened).toHaveBeenCalledWith(row("Keys"), false);
    // a row of the first level has no parent
    row("Frame").focus();
    fireEvent.keyDown(row("Frame"), { key: "ArrowLeft" });
    expect(row("Frame")).toHaveFocus();
  });

  it("open a closed row on Right, and leave keys with a modifier and keys typed in a field alone", () => {
    const own = vi.fn<TreeKeys["own"]>(() => false);
    const { opened, row } = tree(false, { own });
    row("Keys").focus();
    fireEvent.keyDown(row("Keys"), { key: "ArrowRight" });
    expect(opened).toHaveBeenCalledWith(row("Keys"), true);
    fireEvent.keyDown(row("Keys"), { key: "ArrowDown", shiftKey: true });
    expect(row("Keys")).toHaveFocus();
    expect(own).toHaveBeenCalledTimes(2);
  });
});
