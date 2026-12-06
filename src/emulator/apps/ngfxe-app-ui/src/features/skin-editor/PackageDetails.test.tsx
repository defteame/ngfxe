// SPDX-License-Identifier: MPL-2.0
// The package's details (`./PackageDetails.tsx`): its title, author and description typed, each taken on Enter or when
// the field is left, Escape putting the words back; the phones it fits; the id and the version shown, not typed into.

import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { designatorOf, PackageDetails } from "./PackageDetails";

function open(fits: string[] = ["TF-1"]) {
  const set = vi.fn();
  const end = vi.fn();
  render(<PackageDetails manifest={{ ...testPackage(), fits }} version={3} set={set} end={end} />);
  return { set, end, user: userEvent.setup() };
}

describe("the package's details", () => {
  it("sets the title, the author and the description at their paths, each taken on Enter or when it is left", async () => {
    const { set, end, user } = open();
    // the id the larger share of its row beside the version
    expect(document.querySelector("[data-package-id-row]")?.className).toMatch(
      /grid-cols-\[minmax\(0,2fr\)_minmax\(0,1fr\)\]/,
    );
    const description = screen.getByLabelText("Description");
    expect(description).toHaveValue("A package for the editor's tests.");
    // nothing taken while it is typed; emptied and left, taken out
    await user.clear(description);
    expect(set).not.toHaveBeenCalled();
    await user.tab();
    expect(set).toHaveBeenLastCalledWith(["description"], undefined, "Change the description");
    expect(end).toHaveBeenCalledTimes(1);
    // a new line by Shift+Enter, taken on Enter
    await user.clear(description);
    await user.type(description, "Mine.{Shift>}{Enter}{/Shift}Two lines.{Enter}");
    expect(set).toHaveBeenLastCalledWith(["description"], "Mine.\nTwo lines.", "Change the description");
    expect(end).toHaveBeenCalledTimes(2);
    // an empty title said, and not taken: left, the title back
    const title = screen.getByLabelText("Title");
    await user.clear(title);
    expect(screen.getByText("It cannot be empty.")).toBeInTheDocument();
    await user.tab();
    expect(set).not.toHaveBeenCalledWith(["title"], "", expect.anything());
    expect(title).toHaveValue("A test fold");
    // Escape puts the words typed back
    await user.type(title, " two{Escape}");
    expect(title).toHaveValue("A test fold");
    await user.clear(title);
    await user.type(title, "A fold{Enter}");
    expect(set).toHaveBeenLastCalledWith(["title"], "A fold", "Change the package's title");
    expect(screen.getByLabelText("Id")).toHaveAttribute("readonly");
    expect(screen.getByLabelText("Version")).toHaveValue("3");
  });

  it("adds a phone it fits in a designator's form, never twice, and removes one, the last one kept", async () => {
    const { set, user } = open(["TF-1"]);
    const list = screen.getByRole("list", { name: "Phones it fits" });
    expect(within(list).getByRole("button", { name: "Remove TF-1" })).toBeDisabled();
    const field = screen.getByLabelText("Fits");
    await user.type(field, "tf-2{Enter}");
    expect(set).toHaveBeenLastCalledWith(["fits"], ["TF-1", "TF-2"], "Change the phones it fits");
    await user.type(field, "tf-1{Enter}");
    expect(screen.getByText("TF-1 is listed already.")).toBeInTheDocument();
    await user.clear(field);
    await user.type(field, "rh 20{Enter}");
    expect(screen.getByText(/^A type designator/)).toBeInTheDocument();
    expect(set).toHaveBeenCalledTimes(1);
  });

  it("removes a phone of several", async () => {
    const { set, user } = open(["TF-1", "TF-2"]);
    await user.click(screen.getByRole("button", { name: "Remove TF-1" }));
    expect(set).toHaveBeenLastCalledWith(["fits"], ["TF-2"], "Change the phones it fits");
  });

  it("takes a designator in upper case, or the star", () => {
    expect(designatorOf(" nhl-4jx ")).toEqual({ value: "NHL-4JX" });
    expect(designatorOf("*")).toEqual({ value: "*" });
    expect(designatorOf("RH--20")).toHaveProperty("error");
    expect(designatorOf("")).toHaveProperty("error");
  });
});
