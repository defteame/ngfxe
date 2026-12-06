// SPDX-License-Identifier: MPL-2.0
// The settings row: two columns from a 32 rem container, else stacked; the label names its control and the ⓘ stands
// beside it, never inside it, with a finger's 44 px round it; the ⓘ shows the row's help; a check's row is a field's
// height in both densities and checks stand one under the other at that pitch, as a radio's row does; a switch's row is
// named by its words.

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { Caption, CheckRow, FormRow, RadioRow, RowHelp, ToggleRow } from "./form-row";
import { RadioGroup } from "./radio-group";
import { Input, Label } from "./form";
import { classesOf, cssOf, lengthOf } from "./css-test-utils";

afterEach(cleanup);

/** The value of `prop` in the first rule of `css` under a block that starts with `at` (a media or container query). */
function under(css: string, at: string, prop: string): string | null {
  const i = css.indexOf(at);
  if (i < 0) return null;
  const m = new RegExp(`${prop}:\\s*([^;]+);`).exec(css.slice(i));
  return m?.[1]?.trim() ?? null;
}

describe("the settings row", () => {
  it("lays out in two columns where its form's container is 32 rem or wider, stacked under that", async () => {
    const { container } = render(
      <FormRow label="Name" htmlFor="n">
        <Input id="n" />
      </FormRow>,
    );
    const row = container.querySelector('[data-slot="form-row"]');
    const css = await cssOf(classesOf(row));
    expect(css).toMatch(/@container \(width >= 32rem\)/);
    expect(under(css, "@container (width >= 32rem)", "grid-template-columns")).toBe(
      "var(--spacing-form-label) minmax(0,1fr)",
    );
    // stacked: one column, 6 px from the label's line to the control
    expect(css).not.toMatch(/^\s*\.grid \{[^}]*grid-template-columns/m);
    expect(classesOf(row)).toContain("gap-y-1.5");
    // the label cell: a line, the caption after it; in two columns the caption under it and the field's lead above
    const head = container.querySelector('[data-slot="form-row-label"]');
    const hc = await cssOf(classesOf(head));
    expect(under(hc, "@container (width >= 32rem)", "flex-direction")).toBe("column");
    expect(under(hc, "@container (width >= 32rem)", "padding-top")).toBe("var(--spacing-field-lead)");
  });

  it("names its control by its label alone: the ⓘ stands beside the label, never inside it", () => {
    render(
      <FormRow label="Hardware revision" htmlFor="hw" info="About Hardware revision">
        <Input id="hw" />
        <RowHelp>The board the firmware was built for.</RowHelp>
      </FormRow>,
    );
    expect(screen.getByRole("textbox", { name: "Hardware revision" })).toBeTruthy();
    const info = screen.getByRole("button", { name: "About Hardware revision" });
    expect(info.closest("label")).toBeNull();
    const label = document.querySelector("label");
    expect(label?.querySelector('[data-slot="info-toggle"]')).toBeNull();
    // joined to the label's last word by a no-break space, in one line
    expect(label?.nextSibling?.textContent).toBe(" ");
    expect(info.parentElement?.parentElement).toBe(label?.parentElement);
    expect(classesOf(info.parentElement)).toContain("whitespace-nowrap");
  });

  it("shows and hides the row's help with its ⓘ, and shows it where there is no ⓘ", () => {
    render(
      <>
        <FormRow label="Hardware revision" htmlFor="hw" info="About Hardware revision">
          <Input id="hw" />
          <RowHelp data-note="hw">The board the firmware was built for.</RowHelp>
        </FormRow>
        <FormRow label="Operator name" htmlFor="op">
          <Input id="op" />
          <RowHelp data-note="op">Shown on the phone&apos;s screen.</RowHelp>
        </FormRow>
      </>,
    );
    const info = screen.getByRole("button", { name: "About Hardware revision" });
    const help = document.querySelector<HTMLElement>('[data-note="hw"]');
    expect(info.getAttribute("aria-expanded")).toBe("false");
    expect(help?.hidden).toBe(true);
    // it controls the row's control cell, where its help stands
    expect(document.getElementById(info.getAttribute("aria-controls") ?? "")?.contains(help ?? null)).toBe(true);
    fireEvent.click(info);
    expect(info.getAttribute("aria-expanded")).toBe("true");
    expect(help?.hidden).toBe(false);
    expect(document.querySelector<HTMLElement>('[data-note="op"]')?.hidden).toBe(false);
  });

  it("gives the ⓘ a finger's 44 px round it, under a coarse pointer and on a touch laptop, in both densities", async () => {
    render(
      <FormRow label="Name" htmlFor="n" info="About Name">
        <Input id="n" />
      </FormRow>,
    );
    const info = screen.getByRole("button", { name: "About Name" });
    const css = await cssOf(classesOf(info));
    // a touch screen anywhere (`any-pointer: coarse`): a phone's, a tablet's, a touch laptop's in the compact density
    const inset = under(css, "@media (any-pointer: coarse)", "inset");
    expect(inset).not.toBeNull();
    for (const d of ["compact", "comfortable"] as const) {
      const band = lengthOf("var(--spacing-icon-xs)", d) - 2 * lengthOf(inset ?? "", d);
      expect(band, d).toBeCloseTo(44, 5);
    }
    // in the line of words, its box the icon's: the label's line keeps its height
    expect(classesOf(info)).toEqual(expect.arrayContaining(["inline", "align-middle"]));
    expect(classesOf(info.querySelector("svg"))).toContain("size-icon-xs");
  });

  it("puts its caption in its control's description", () => {
    render(
      <FormRow label="Call speech codec" htmlFor="c" caption={<Caption>On restart</Caption>}>
        {(row) => <Input id="c" aria-describedby={row.describedBy} />}
      </FormRow>,
    );
    const field = screen.getByRole("textbox", { name: "Call speech codec" });
    expect(field.getAttribute("aria-describedby")).not.toBeNull();
    expect(document.getElementById(field.getAttribute("aria-describedby") ?? "")?.textContent).toBe("On restart");
  });

  it("draws a check's row a field's height in both densities, and checks one under another at that pitch", async () => {
    const { container } = render(
      <FormRow label="Plugs" labelId="plugs">
        <CheckRow>SIM card inserted</CheckRow>
        <CheckRow>Charger plugged in</CheckRow>
      </FormRow>,
    );
    const [first] = [...container.querySelectorAll('[data-slot="check-row"]')];
    const css = await cssOf(classesOf(first ?? null));
    const below = /padding-bottom:\s*([^;]+);/.exec(css)?.[1] ?? "";
    const both = under(css, "@container (width >= 32rem)", "padding-block") ?? "";
    for (const d of ["compact", "comfortable"] as const) {
      const line = lengthOf("var(--text-body--line-height)", d);
      const field = lengthOf("var(--spacing-input)", d);
      // stacked: its words at the top, twice the lead under them; in two columns the lead above and under
      expect(line + lengthOf(below, d), d).toBeCloseTo(field, 5);
      expect(line + 2 * lengthOf(both, d), d).toBeCloseTo(field, 5);
    }
    // the pitch of checks one under another: 32 px compact, 44 comfortable
    expect(lengthOf("var(--text-body--line-height)", "compact") + lengthOf(below, "compact")).toBeCloseTo(32, 5);
    expect(lengthOf("var(--text-body--line-height)", "comfortable") + lengthOf(below, "comfortable")).toBeCloseTo(
      44,
      5,
    );
    // the last check in its cell: no room under it (the next row the form's gap from its words)
    expect(classesOf(first ?? null)).toContain("last:pb-0");
    // no target's height of its own; the box on the words' first line
    expect(classesOf(first ?? null)).not.toContain("min-h-target");
    expect(classesOf(first?.firstElementChild ?? null)).toContain("h-(--text-body--line-height)");
    // the control cell's gap cancelled between two checks
    const cell = container.querySelector('[data-slot="form-row-control"]');
    const cc = await cssOf(classesOf(cell));
    expect(cc).toMatch(/gap:\s*calc\(var\(--spacing\) \* 2\)/);
    expect(cc).toMatch(
      /\[data-slot=check-row\]\s*\+\s*\[data-slot=check-row\][^{]*\{\s*margin-top:\s*calc\(var\(--spacing\) \* -2\)/,
    );
  });

  it("names a check by its words in the text's colour, and keeps a disabled check's reason in sight", () => {
    render(
      <CheckRow disabled note="Choose a SIM card above first">
        Headset plugged in
      </CheckRow>,
    );
    const box = screen.getByRole("checkbox", { name: "Headset plugged in" });
    expect(document.getElementById(box.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "Choose a SIM card above first",
    );
    expect(classesOf(document.querySelector("label"))).toContain("text-foreground");
  });

  it("puts a check's end after its words, on their first line, outside its name", () => {
    render(
      <CheckRow end={<span data-testid="n">12</span>} note="Kept for a week">
        Calls
      </CheckRow>,
    );
    const box = screen.getByRole("checkbox", { name: "Calls" });
    const row = box.closest('[data-slot="check-row"]');
    const end = row?.querySelector('[data-slot="check-row-end"]') ?? null;
    expect(end?.textContent).toBe("12");
    expect(row?.lastElementChild).toBe(end);
    // as tall as the words' first line, as the box's cell is
    expect(classesOf(end)).toEqual(expect.arrayContaining(["ml-auto", "h-(--text-body--line-height)", "items-center"]));
  });

  it("names a switch's row by its words and says its state by aria-checked, no word of its own", () => {
    render(<ToggleRow defaultChecked={false}>Charger plugged in</ToggleRow>);
    const sw = screen.getByRole("switch", { name: "Charger plugged in" });
    expect(sw.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(sw);
    expect(sw.getAttribute("aria-checked")).toBe("true");
    const row = sw.closest('[data-slot="toggle-row"]');
    expect(row?.textContent).toBe("Charger plugged in");
  });
});

describe("a field's label", () => {
  it("is in the secondary words' colour, an option's own words in the text's", () => {
    render(
      <>
        <Label htmlFor="a">Name</Label>
        <Label htmlFor="b" tone="foreground">
          SIM card inserted
        </Label>
        <Label htmlFor="c" size="note">
          FBUS cable
        </Label>
      </>,
    );
    const [field, option, sub] = [...document.querySelectorAll("label")];
    expect(classesOf(field ?? null)).toContain("text-muted-foreground");
    expect(classesOf(option ?? null)).toContain("text-foreground");
    expect(classesOf(sub ?? null)).toEqual(expect.arrayContaining(["text-note", "text-muted-foreground"]));
  });

  it("draws a radio's row as a check's: named by its words, its first line at the field's lead, one under another", () => {
    const { container } = render(
      <RadioGroup defaultValue="kept">
        <RadioRow value="kept">Kept</RadioRow>
        <RadioRow value="replaced" note="The view's own taken out first">
          Replaced
        </RadioRow>
      </RadioGroup>,
    );
    expect(screen.getByRole("radio", { name: "Kept" }).getAttribute("aria-checked")).toBe("true");
    const replaced = screen.getByRole("radio", { name: "Replaced" });
    expect(document.getElementById(replaced.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "The view's own taken out first",
    );
    const [kept] = [...container.querySelectorAll('[data-slot="radio-row"]')];
    const check = render(<CheckRow>Kept</CheckRow>).container.querySelector('[data-slot="check-row"]');
    expect(kept?.className).toBe(check?.className);
  });
});
