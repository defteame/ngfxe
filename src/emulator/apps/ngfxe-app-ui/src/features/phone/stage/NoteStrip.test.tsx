// SPDX-License-Identifier: MPL-2.0
// The room of the notes' strip (`./NoteStrip.tsx`): a note's while it is said, and none before it and after it, whatever
// the note is and whatever ended it, nor for one that goes by itself in a moment. The strip is 44 px high here with a
// word in it (the tests' page lays nothing out).

import { act, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { askFrame, keepFrame, laidNow, UPRIGHT } from "@ngfxe/ui-kit/frame";
import { SHOWN_AS_KEY } from "../../../store/ui";
import { runningPhone } from "../../../test/app";
import { page } from "../../../test/page";
import { NoteStripContext, useNoteStrip } from "./NoteStrip";
import { StageNote } from "./StageNote";

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.matches("[data-note-strip]") && this.childElementCount > 0 ? 44 : 0;
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

const ROUND = { words: "Turn the menus", act: () => undefined };

describe("the strip's room", () => {
  type Note = Pick<ComponentProps<typeof StageNote>, "acts" | "rank"> & { "data-passing"?: string };
  function Stage({ notes }: { notes: readonly Note[] }) {
    const { place, height, passes, strip } = useNoteStrip(false);
    return (
      <main data-room={passes ? 0 : height}>
        <NoteStripContext value={place}>
          {notes.map((note, i) => (
            <StageNote key={i} {...note}>
              Hold it sideways
            </StageNote>
          ))}
        </NoteStripContext>
        {strip}
      </main>
    );
  }
  it.each([
    ["words alone", [{}], 44],
    ["words and a button", [{ acts: [ROUND] }], 44],
    ["words and two buttons", [{ acts: [ROUND, { ...ROUND, words: "Turn with my phone" }] }], 44],
    ["two notes in one place", [{}, { rank: "turn", acts: [ROUND] }], 44],
    ["words that pass", [{ rank: "sound", "data-passing": "" }], 0],
    ["words that pass before words that stay", [{ rank: "sound", "data-passing": "" }, { rank: "turn" }], 44],
  ] satisfies [string, Note[], number][])("is right with %s, and gone with them", async (_, notes, high) => {
    const { rerender } = render(<Stage notes={[]} />);
    const roomWith = async (of: ComponentProps<typeof Stage>["notes"]) => {
      rerender(<Stage notes={of} />);
      // what the strip holds is seen a moment later
      await act(() => Promise.resolve());
      return Number(screen.getByRole("main").dataset.room);
    };
    expect(await roomWith([])).toBe(0);
    expect(await roomWith(notes)).toBe(high);
    expect(await roomWith([])).toBe(0);
  });
});

describe("a phone that lies on its side in a page that stands", () => {
  const LID = "phone:communicator";
  const hint = () => document.querySelector("[data-hint=turn]:not([style*=hidden])");
  const room = () => document.querySelector<HTMLElement>("[data-phone-room]")?.style.bottom;
  it("is told of once, a press of the phone leaves that as it is, and the phone has all of the room after it", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    page(390, 760, true);
    const unkept = keepFrame();
    try {
      const h = await runningPhone(LID, {
        mock: { tickMs: 20, skins: "communicator" },
        kept: { [SHOWN_AS_KEY]: JSON.stringify({ [LID]: { open: "whole" } }) },
      });
      expect(room()).toBe("0px");
      act(() => {
        h.store.getState().setPose(1);
      });
      await waitFor(() => {
        expect(hint()).not.toBeNull();
      });
      expect([laidNow().turn, room()]).toEqual([90, "44px"]);
      const phone = document.querySelector("[data-phone-keys]") ?? document.body;
      act(() => {
        phone.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, pointerId: 1 }));
        phone.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerId: 1 }));
      });
      await act(() => vi.advanceTimersByTimeAsync(3000));
      expect([hint() !== null, room()]).toEqual([true, "44px"]);
      await act(() => vi.advanceTimersByTimeAsync(8000));
      expect([hint(), h.store.getState().turnSeen, room()]).toEqual([null, true, "0px"]);
    } finally {
      unkept();
      askFrame(UPRIGHT);
    }
  });
});
