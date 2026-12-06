// SPDX-License-Identifier: MPL-2.0
// The hardware revisions a new phone may be made as: those the emulator runs that its firmware runs on — the table's
// build's boards, else the board its image was made on.

import { describe, expect, it } from "vitest";

import type { ImageCard, RevisionSupport } from "../../core/types";
import { revisionsFor } from "./revisions";

const rev = (board: string, runs = true): RevisionSupport =>
  ({ board, name: board.toUpperCase(), runs }) as RevisionSupport;
const IMAGE = { build: "", board: "b2" } as ImageCard;
const ALL = [rev("b1"), rev("b2"), rev("b3", false)];

describe("the revisions a new phone may be made as", () => {
  it("are none to choose where there is no image or one revision", () => {
    expect(revisionsFor(undefined, ALL, null)).toEqual([]);
    expect(revisionsFor(IMAGE, [rev("b1")], null)).toEqual([]);
  });

  it("are those the emulator runs that the image's board is, with no build in the table", () => {
    expect(revisionsFor(IMAGE, ALL, null).map((r) => r.board)).toEqual(["b2"]);
  });
});
