// SPDX-License-Identifier: MPL-2.0
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { NumberField } from "./NumberField";

/** A field of `value`, taking numbers above 0, each applied one recorded. */
function field(value: number | null = 10) {
  const applied: number[] = [];
  const parent = vi.fn();
  render(
    <div onKeyDown={parent}>
      <NumberField
        label="w"
        value={value}
        fine
        take={(n) => (n > 0 ? { value: n } : { error: "A number above 0." })}
        apply={(n) => applied.push(n)}
      />
    </div>,
  );
  return { applied, parent, input: screen.getByLabelText("w"), user: userEvent.setup() };
}

describe("a number field", () => {
  it("applies what is typed at Enter, worked on the value shown, and not while a word is composed", async () => {
    const { applied, input, user } = field();
    await user.clear(input);
    await user.type(input, "+5");
    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    expect(applied).toEqual([]);
    await user.keyboard("{Enter}");
    expect(applied).toEqual([15]);
  });

  it("steps by the arrows: 1, Shift 10, Alt a tenth", async () => {
    const { applied, input, user } = field();
    input.focus();
    await user.keyboard("{ArrowUp}{Shift>}{ArrowUp}{/Shift}{Alt>}{ArrowUp}{/Alt}");
    expect(applied).toEqual([11, 20, 10.1]);
    // a step the field does not take: said under it, not applied
    await user.keyboard("{Shift>}{ArrowDown}{/Shift}");
    expect(screen.getByText("A number above 0.")).toBeInTheDocument();
    expect(applied).toEqual([11, 20, 10.1]);
  });

  it("puts the value back on Escape, going no further only while words are typed", async () => {
    const { applied, parent, input, user } = field();
    await user.clear(input);
    await user.type(input, "3");
    await user.keyboard("{Escape}");
    expect(input).toHaveValue("10");
    expect(parent).not.toHaveBeenCalledWith(expect.objectContaining({ key: "Escape" }));
    await user.keyboard("{Escape}");
    expect(parent).toHaveBeenCalledWith(expect.objectContaining({ key: "Escape" }));
    expect(applied).toEqual([]);
  });

  it("says why under it at Enter, and leaves no error once left", async () => {
    const { applied, input, user } = field();
    await user.clear(input);
    await user.type(input, "0{Enter}");
    expect(screen.getByText("A number above 0.")).toBeInTheDocument();
    expect(input).toHaveAttribute("aria-invalid", "true");
    await user.tab();
    expect(input).toHaveValue("10");
    expect(screen.queryByText("A number above 0.")).toBeNull();
    expect(input).not.toHaveAttribute("aria-invalid");
    expect(applied).toEqual([]);
  });
});
