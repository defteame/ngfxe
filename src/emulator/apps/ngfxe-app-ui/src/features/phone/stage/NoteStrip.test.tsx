// SPDX-License-Identifier: MPL-2.0
// The room of the notes' strip (`./NoteStrip.tsx`): a note's while it is said, and none before it and after it, whatever
// the note is and whatever ended it, nor for one that goes by itself in a moment. The strip is 44 px high here with a
// word in it (the tests' page lays nothing out).

import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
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

const ON = { words: "Switch it on", act: () => undefined };

describe("the strip's room", () => {
  type Note = Pick<ComponentProps<typeof StageNote>, "acts" | "rank" | "room">;
  function Stage({ notes, pressed }: { notes: readonly Note[]; pressed?: () => void }) {
    const { place, height, gives, strip } = useNoteStrip({ shown: true, quiet: false, full: false });
    return (
      <main data-room={gives === "none" ? 0 : height} data-most={gives} onPointerDown={pressed}>
        <NoteStripContext value={place}>
          {notes.map((note, i) => (
            <StageNote key={i} {...note}>
              The phone is off
            </StageNote>
          ))}
        </NoteStripContext>
        {strip}
      </main>
    );
  }
  it.each([
    ["words alone", [{}], 44],
    ["words and a button", [{ acts: [ON] }], 44],
    ["words and two buttons", [{ acts: [ON, { ...ON, words: "Later" }] }], 44],
    ["two notes in one place", [{ acts: [ON] }, { rank: "sound" }], 44],
    ["words that pass", [{ rank: "sound", room: "none" }], 0],
    ["words that pass before words that stay", [{ rank: "sound", room: "none" }, {}], 44],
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

  it("keeps a finger on a note's words or its button from the stage, whose keys may lie under them", async () => {
    const pressed = vi.fn();
    const act = vi.fn();
    const stage = (notes: readonly Note[]) => <Stage notes={notes} pressed={pressed} />;
    const { rerender } = render(stage([]));
    rerender(stage([{ acts: [{ ...ON, act }] }]));
    const button = await screen.findByRole("button", { name: ON.words });
    for (const at of [screen.getByText("The phone is off"), button])
      fireEvent.pointerDown(at, { pointerType: "touch" });
    expect(pressed).not.toHaveBeenCalled();
    // the button acts all the same
    fireEvent.click(button, { detail: 1 });
    expect(act).toHaveBeenCalledOnce();
    fireEvent.pointerDown(screen.getByRole("main"), { pointerType: "touch" });
    expect(pressed).toHaveBeenCalledOnce();
  });
});

describe("a phone that lies on its side in a page that stands", () => {
  const LID = "phone:communicator";
  const said = () => document.querySelector("[data-note-strip]")?.textContent;
  const room = () => document.querySelector<HTMLElement>("[data-phone-room]")?.style.bottom;
  it("has all of the room, and nothing is said of how it is held", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    page(390, 760, true);
    const unkept = keepFrame();
    try {
      const h = await runningPhone(LID, {
        mock: { tickMs: 20, skins: "communicator" },
        kept: { [SHOWN_AS_KEY]: JSON.stringify({ [LID]: { open: "whole" } }) },
      });
      expect([said(), room()]).toEqual(["", "0px"]);
      act(() => {
        h.store.getState().setPose(1);
      });
      await waitFor(() => {
        expect(laidNow().turn).toBe(90);
      });
      for (let passed = 0; passed < 12_000; passed += 400) {
        expect([said(), room()]).toEqual(["", "0px"]);
        await act(() => vi.advanceTimersByTimeAsync(400));
      }
    } finally {
      unkept();
      askFrame(UPRIGHT);
    }
  });
});
