// SPDX-License-Identifier: MPL-2.0
// The popover: opened by its trigger, named by its title, an open overlay while it is drawn; closed by Escape and by a
// press outside, which goes no further (what lies under it never sees the press); a press inside it is its own; a
// command in it closes it through `usePopover`.

import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { overlayOpen } from "../overlay";
import { Button } from "./button";
import { Popover, PopoverContent, PopoverNote, PopoverTrigger, usePopover } from "./popover";

afterEach(cleanup);

/** A command that closes the popover round it. */
function Done() {
  const { close } = usePopover();
  return <Button onClick={close}>Done</Button>;
}

function Demo({ onOutside }: { onOutside?: () => void }) {
  const [on, setOn] = useState(false);
  return (
    <>
      <button type="button" onClick={onOutside}>
        Under
      </button>
      <Popover>
        <PopoverTrigger>
          <Button>Mirror</Button>
        </PopoverTrigger>
        <PopoverContent title="Mirror" heading>
          <label>
            <input
              type="checkbox"
              checked={on}
              onChange={() => {
                setOn(!on);
              }}
            />
            On
          </label>
          <PopoverNote>What mirrors across the axis is edited as one.</PopoverNote>
          <Done />
        </PopoverContent>
      </Popover>
    </>
  );
}

const panel = () => document.querySelector('[data-slot="popover-content"]');

describe("the popover", () => {
  it("opens from its trigger, named by its title, an open overlay; Escape closes it", async () => {
    const user = userEvent.setup();
    render(<Demo />);
    expect(panel()).toBeNull();
    await user.click(screen.getByRole("button", { name: "Mirror" }));
    const dialog = await screen.findByRole("dialog", { name: "Mirror" });
    expect(dialog.textContent).toContain("What mirrors across the axis is edited as one.");
    expect(overlayOpen()).toBe(true);
    // a control in it keeps it open
    await user.click(screen.getByRole("checkbox", { name: "On" }));
    expect(screen.getByRole<HTMLInputElement>("checkbox", { name: "On" }).checked).toBe(true);
    expect(panel()).not.toBeNull();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(panel()).toBeNull();
    });
    expect(overlayOpen()).toBe(false);
  });

  it("closes at a press outside, which goes no further", async () => {
    let under = 0;
    render(
      <Demo
        onOutside={() => {
          under++;
        }}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Mirror" }));
    await screen.findByRole("dialog", { name: "Mirror" });
    // the outside press is taken from the next task on: the press that opened it never counts
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    const outside = screen.getByRole("button", { name: "Under" });
    fireEvent.pointerDown(outside, { pointerId: 1, button: 0 });
    fireEvent.pointerUp(outside, { pointerId: 1, button: 0 });
    fireEvent.click(outside);
    await waitFor(() => {
      expect(panel()).toBeNull();
    });
    expect(under).toBe(0);
  });

  it("closes from a command in it", async () => {
    const user = userEvent.setup();
    render(<Demo />);
    await user.click(screen.getByRole("button", { name: "Mirror" }));
    await user.click(await screen.findByRole("button", { name: "Done" }));
    await waitFor(() => {
      expect(panel()).toBeNull();
    });
  });
});
