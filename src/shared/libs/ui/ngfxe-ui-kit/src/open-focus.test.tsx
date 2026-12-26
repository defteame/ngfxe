// SPDX-License-Identifier: MPL-2.0
// A dialog's opening focus by what opened it: a pointer's press leaves a select or a switch unfocused (the dialog
// itself takes the focus, no ring) and still gives a text field its focus; a key gives the first control its focus. A
// menu's or the palette's row the pointer moved to shows its highlight alone, the ring the keyboard's.

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { Command, CommandItem, CommandList } from "./components/command";
import { Dialog, DialogContent, DialogTitle } from "./components/dialog";
import { Input } from "./components/form";
import { MENU_ITEM } from "./components/menu-row";
import { NativeSelect, NativeSelectOption } from "./components/native-select";
import { pointerLast } from "./open-focus";
import { outsidePress } from "./outsidePress";

afterEach(cleanup);

function Opened({ first }: { first: "select" | "field" }) {
  return (
    <Dialog open>
      <DialogContent aria-describedby={undefined}>
        <DialogTitle>Add a view</DialogTitle>
        {first === "select" ? (
          <select aria-label="Side">
            <option>Top</option>
          </select>
        ) : (
          <input aria-label="Name" />
        )}
      </DialogContent>
    </Dialog>
  );
}

describe("a dialog's opening focus", () => {
  it("opened by a pointer, rests on the dialog where its first control is a select", async () => {
    fireEvent.pointerDown(document.body);
    render(<Opened first="select" />);
    await waitFor(() => {
      expect(document.activeElement?.getAttribute("data-slot")).toBe("dialog-content");
    });
    expect(screen.getByRole("combobox", { name: "Side" })).not.toBe(document.activeElement);
  });

  it("opened by a pointer, still gives a text field its focus", async () => {
    fireEvent.pointerDown(document.body);
    render(<Opened first="field" />);
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Name" }));
    });
  });

  it("opened by a key, gives its first control the focus", async () => {
    fireEvent.keyDown(document.body, { key: "Enter" });
    render(<Opened first="select" />);
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Side" }));
    });
  });
});

describe("a row the pointer moved to", () => {
  it("shows the highlight alone: a mouse's move says the pointer, a key brings the ring back", () => {
    fireEvent.keyDown(document, { key: "ArrowDown" });
    expect(document.documentElement.dataset.input).toBe("keyboard");
    // a finger's move is no hover
    fireEvent.pointerMove(document, { pointerType: "touch", movementX: 4, movementY: 0 });
    expect(document.documentElement.dataset.input).toBe("keyboard");
    fireEvent.pointerMove(document, { pointerType: "mouse", movementX: 4, movementY: 2 });
    expect(document.documentElement.dataset.input).toBe("pointer");
    fireEvent.keyDown(document, { key: "ArrowDown" });
    expect(document.documentElement.dataset.input).toBe("keyboard");
  });

  it("takes no ring in a menu, an action sheet or the palette while the pointer moved last", () => {
    // the keyboard's ring, laid off under the pointer: Radix and cmdk move the focus (and the palette its choice) with it
    expect(MENU_ITEM).toContain("in-data-[input=pointer]:focus-visible:outline-none");
    render(
      <Command>
        <CommandList>
          <CommandItem>Pause</CommandItem>
        </CommandList>
      </Command>,
    );
    expect(screen.getByText("Pause").className).toContain("in-data-[input=pointer]:data-[selected=true]:outline-none");
  });
});

describe("a press outside an open sheet or menu", () => {
  it("is the pointer's, though it goes no further", async () => {
    let closed = false;
    const stop = outsidePress(() => {
      closed = true;
    });
    // it listens from the next task on
    await new Promise((done) => setTimeout(done, 0));
    fireEvent.keyDown(document, { key: "Enter" });
    expect(pointerLast()).toBe(false);
    fireEvent.pointerDown(document.body);
    stop();
    expect(closed).toBe(true);
    expect(pointerLast()).toBe(true);
  });
});

describe("a select the pointer focused", () => {
  it("shows no ring until a key is used, where a text field keeps its ring on a click", () => {
    render(
      <>
        <NativeSelect aria-label="Kind">
          <NativeSelectOption>Games or Applications (cable)</NativeSelectOption>
        </NativeSelect>
        <Input aria-label="Name" />
      </>,
    );
    expect(screen.getByRole("combobox", { name: "Kind" }).className).toContain(
      "in-data-[input=pointer]:focus-visible:outline-none",
    );
    expect(screen.getByRole("textbox", { name: "Name" }).className).not.toContain("in-data-[input=pointer]");
    // a press on it says the pointer; a key, the keyboard
    fireEvent.pointerDown(screen.getByRole("combobox", { name: "Kind" }), { pointerType: "mouse" });
    expect(document.documentElement.dataset.input).toBe("pointer");
    fireEvent.keyDown(document, { key: "ArrowDown" });
    expect(document.documentElement.dataset.input).toBe("keyboard");
  });
});
