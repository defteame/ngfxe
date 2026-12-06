// SPDX-License-Identifier: MPL-2.0
// A field that filters a list (its clear button only while it holds words, the focus back in it once cleared), and a
// field with a word before what is typed (the word no part of its name).

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { PrefixInput } from "./prefix-input";
import { SearchField } from "./search-field";

afterEach(cleanup);

function Filter() {
  const [v, setV] = useState("");
  return <SearchField aria-label="Filter the rows" clearLabel="Clear the filter" value={v} onValueChange={setV} />;
}

describe("a search field", () => {
  it("clears what it holds by its button, shown only while it holds words, and keeps the focus", () => {
    render(<Filter />);
    const field = screen.getByRole<HTMLInputElement>("searchbox", { name: "Filter the rows" });
    expect(screen.queryByRole("button", { name: "Clear the filter" })).toBeNull();
    fireEvent.change(field, { target: { value: "lsk" } });
    expect(field.value).toBe("lsk");
    fireEvent.click(screen.getByRole("button", { name: "Clear the filter" }));
    expect(field.value).toBe("");
    expect(document.activeElement).toBe(field);
    expect(screen.queryByRole("button", { name: "Clear the filter" })).toBeNull();
  });
});

describe("a field with a word before it", () => {
  it("is named by its own label, the word drawn beside what is typed", () => {
    render(<PrefixInput prefix="X" aria-label="x" defaultValue="40" />);
    const field = screen.getByRole<HTMLInputElement>("textbox", { name: "x" });
    expect(field.value).toBe("40");
    const word = document.querySelector('[data-slot="prefix-input-prefix"]');
    expect(word?.textContent).toBe("X");
    expect(word?.getAttribute("aria-hidden")).toBe("true");
  });
});
