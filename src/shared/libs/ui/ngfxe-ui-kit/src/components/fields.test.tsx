// SPDX-License-Identifier: MPL-2.0
// A dialog's parts: a field (its label naming its control, its help and its error describing it, the error marking it
// wrong), a file chosen (Choose…, then its name and size with Replace… and Remove), a path that breaks at its folders,
// a choice that is a row of its own, and the one table.

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { ChoiceRow } from "./choice-row";
import { FilePick } from "./file-pick";
import { Input } from "./form";
import { FormField, FormFields } from "./form-field";
import { PathLine } from "./path-line";
import { CellNote, Table, TableBody, TableCell, TableHead, TableHeader, TableNote, TableRow } from "./table";

afterEach(cleanup);

describe("a dialog's field", () => {
  it("names its control by its label, stacked over it, its help describing it", () => {
    render(
      <FormFields>
        <FormField label="Number" help="Digits, a + at the start">
          <Input />
        </FormField>
      </FormFields>,
    );
    const field = screen.getByRole("textbox", { name: "Number" });
    expect(field.getAttribute("aria-describedby")).toBe(`${field.id}-help`);
    expect(field.hasAttribute("aria-invalid")).toBe(false);
    expect(document.querySelector('[data-slot="form-field"]')?.className.split(/\s+/)).toEqual(
      expect.arrayContaining(["flex-col", "gap-1.5"]),
    );
    expect(document.querySelector('[data-slot="form-fields"]')?.className.split(/\s+/)).toContain("gap-4");
  });

  it("marks an optional field, and a wrong one by its error line, keeping the control's own description", () => {
    render(
      <FormField label="Name" optional error={<>demo-phone is taken</>}>
        <Input aria-describedby="elsewhere" />
      </FormField>,
    );
    const field = screen.getByRole("textbox", { name: "Name" });
    expect(screen.getByText("(optional)").className.split(/\s+/)).toContain("text-muted-foreground");
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(field.getAttribute("aria-describedby")).toBe(`elsewhere ${field.id}-error`);
    expect(screen.getByText("demo-phone is taken").className.split(/\s+/)).toContain("text-destructive");
  });
});

describe("a file chosen", () => {
  it("offers Choose… before a choice, its name and size with Replace… and Remove after it", () => {
    const picked: string[] = [];
    let removed = 0;
    const { rerender } = render(
      <FilePick file={null} onPick={(f) => picked.push(f.name)} onRemove={() => removed++} accept=".jar" />,
    );
    expect(screen.getByRole("button", { name: "Choose…" })).toBeTruthy();
    const input = document.querySelector<HTMLInputElement>('input[type="file"]');
    expect(input?.accept).toBe(".jar");
    if (input === null) throw new Error("no picker");
    fireEvent.change(input, { target: { files: [new File(["x"], "game.jar")] } });
    expect(picked).toEqual(["game.jar"]);
    rerender(
      <FilePick
        file={{ name: "game.jar", size: 2048 }}
        onPick={(f) => picked.push(f.name)}
        onRemove={() => removed++}
        thumbnail="data:image/png;base64,AA=="
      />,
    );
    // in the unit a limit is said in, its bytes at hand
    expect(document.querySelector('[data-slot="file-pick-name"]')?.textContent).toMatch(/^game\.jar\u00a0· 2\.0 KB$/);
    expect(screen.getByTitle("2,048 bytes")).toBeTruthy();
    expect(document.querySelector('[data-slot="file-pick-thumbnail"]')).not.toBeNull();
    expect(screen.getByRole("button", { name: "Replace…" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(removed).toBe(1);
  });
});

describe("a path", () => {
  it("says what holds it, then the path in the code's face, breakable after each slash", () => {
    render(<PathLine lead="In this browser:" path="/ngfxe/phones/my-6220" />);
    const line = document.querySelector('[data-slot="path-line"]');
    expect(line?.textContent).toBe("In this browser: /ngfxe/phones/my-6220");
    const code = line?.querySelector(".font-mono");
    expect(code?.querySelectorAll("wbr")).toHaveLength(3);
  });

  it("breaks a desktop's path after each backslash, and stands in a control's words as a span", () => {
    render(<PathLine inline path={"C:\\ngfxe\\phones\\my-6220"} />);
    const line = document.querySelector('[data-slot="path-line"]');
    expect(line?.tagName).toBe("SPAN");
    expect(line?.textContent).toBe("C:\\ngfxe\\phones\\my-6220");
    expect(line?.querySelectorAll("wbr")).toHaveLength(3);
  });
});

describe("a choice of a row", () => {
  it("is named by its title and described by its line, in its tone", () => {
    render(
      <ChoiceRow
        icon={<svg />}
        title="Open the demo"
        description="A phone with no firmware of yours"
        tone="recommended"
      />,
    );
    const b = screen.getByRole("button", { name: "Open the demo" });
    expect(b.getAttribute("data-tone")).toBe("recommended");
    expect(b.getAttribute("aria-describedby")).toBeTruthy();
    // a recommended choice: the clickable card in the selection's line
    expect(b.className.split(/\s+/)).toEqual(expect.arrayContaining(["w-full", "border", "border-selected-border"]));
    cleanup();
    render(<ChoiceRow title="Back to Home" />);
    // a neutral choice is the same clickable card
    const neutral = screen.getByRole("button", { name: "Back to Home" }).className.split(/\s+/);
    expect(neutral).toEqual(expect.arrayContaining(["border", "bg-card"]));
  });
});

describe("the one table", () => {
  it("keeps its key column narrow and whole, its description a muted line in its cell", () => {
    render(
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead keyed>Flag</TableHead>
            <TableHead>Value</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          <TableRow>
            <TableCell keyed>--dsp</TableCell>
            <TableCell>
              lle<CellNote>The DSP's own code</CellNote>
            </TableCell>
          </TableRow>
        </TableBody>
      </Table>,
    );
    const head = screen.getByRole("columnheader", { name: "Flag" }).className.split(/\s+/);
    expect(head).toEqual(expect.arrayContaining(["w-0", "whitespace-nowrap", "text-note", "text-muted-foreground"]));
    expect(screen.getByText("The DSP's own code").className.split(/\s+/)).toContain("text-muted-foreground");
    expect(document.querySelector('[data-slot="table-box"]')?.className.split(/\s+/)).toContain("overflow-x-auto");
  });

  it("sets a row's description across the row under it, no line between them", () => {
    render(
      <Table>
        <TableBody>
          <TableRow joined>
            <TableCell keyed>dsp.xlat</TableCell>
            <TableCell>off</TableCell>
          </TableRow>
          <TableNote span={2}>The DSP translator</TableNote>
        </TableBody>
      </Table>,
    );
    const row = screen.getByText("dsp.xlat").closest("tr")?.className.split(/\s+/);
    expect(row).toEqual(expect.arrayContaining(["border-b-0", "*:pb-0"]));
    const note = screen.getByText("The DSP translator");
    expect(note.closest("td")?.getAttribute("colspan")).toBe("2");
    expect(note.className.split(/\s+/)).toContain("text-muted-foreground");
  });
});
