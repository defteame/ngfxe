// SPDX-License-Identifier: MPL-2.0
// *Import outlines from SVG…* (`./ImportOutlines.tsx`): a drawing read by the core, its answer previewed and listed
// before anything changes, Import applying it as one change, Cancel leaving everything; a drawing refused whole, in the
// core's words.

import type { SkinSvgImported } from "@ngfxe/core";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { docOf, outlineOf, type SkinDoc } from "../../model/skin-edit/document";
import { testPackage } from "../../test/skinDoc";
import { ImportOutlines } from "./ImportOutlines";

const VIEW = { look: 0, view: 0 };

/** The core's answer the stub gives: key 1 replaced in the manifest it returns, a shape left alone, one refused. */
function answer(): SkinSvgImported {
  const pkg = testPackage();
  const front = pkg.looks[0]?.kind === "picture" ? pkg.looks[0].views[0] : undefined;
  const key1 = front?.keys?.[0];
  if (key1 !== undefined) {
    key1.outline = [
      [101, 601],
      [181, 601],
      [181, 651],
    ];
  }
  return {
    manifest: JSON.stringify(pkg),
    rows: [
      {
        name: "key-1",
        item: "key 1",
        outcome: "replaced",
        reason: "",
        outline: "[[101,601],[181,601],[181,651]]",
      },
      { name: "background", item: "", outcome: "left_alone", reason: "no known kind" },
      { name: "key-11", item: "", outcome: "refused", reason: "key-11: the TF-1 has no key 11" },
    ],
    unknown: [],
    lines: [],
  };
}

const svgFile = () => new File(['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 1000"/>'], "keys.svg");

function open(read: (svg: string) => Promise<SkinSvgImported>) {
  const doc = docOf(testPackage());
  const onImport = vi.fn<(d: SkinDoc) => void>();
  const onClose = vi.fn();
  render(<ImportOutlines doc={doc} view={VIEW} picture={null} read={read} onImport={onImport} onClose={onClose} />);
  return { doc, onImport, onClose, user: userEvent.setup() };
}

describe("Import outlines from SVG", () => {
  it("shows the core's answer before anything changes, and Import applies it as one change", async () => {
    const read = vi.fn((svg: string) =>
      Promise.resolve(svg.includes("<svg") ? answer() : { manifest: "", rows: [], unknown: [], lines: [] }),
    );
    const { onImport, onClose, user } = open(read);
    const dialog = screen.getByRole("dialog", { name: "Import outlines from SVG" });
    expect(within(dialog).getByText(/Replaces the outlines of Open · Front named/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Import" })).toBeDisabled();
    await user.upload(within(dialog).getByLabelText("SVG drawing"), svgFile());
    expect(read).toHaveBeenCalledTimes(1);
    // the list, by status, refusals with their reasons
    expect(await within(dialog).findByRole("heading", { name: "Replaced (1)" })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: "Left alone (1)" })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: "Refused (1)" })).toBeInTheDocument();
    expect(within(dialog).queryByRole("heading", { name: /^Added/ })).toBeNull();
    expect(within(dialog).getByText(/the TF-1 has no key 11/)).toBeInTheDocument();
    // each row marked by its status, for the browser's scenes
    expect(dialog.querySelectorAll('[data-import-row="refused"]')).toHaveLength(1);
    expect(dialog.querySelector('[data-import-row="left"]')).toHaveTextContent("background — no known kind");
    // the preview: the view's own outlines, the imported one over them
    const preview = within(dialog).getByRole("img", { name: "The imported outlines over Open · Front" });
    expect(preview.querySelectorAll('[data-import="imported"]')).toHaveLength(1);
    // drawn in the guides' colour, the file chosen named beside the kit's button
    expect(preview.querySelector('[data-import="imported"]')?.getAttribute("class")).toContain("stroke-edit-guide");
    expect(within(dialog).getByRole("button", { name: "Choose another SVG…" })).toBeInTheDocument();
    expect(within(dialog).getByText(/^keys\.svg/)).toBeInTheDocument();
    expect(preview.querySelectorAll('[data-import="current"]').length).toBeGreaterThan(5);
    expect(onImport).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Import" }));
    expect(onImport).toHaveBeenCalledTimes(1);
    const next = onImport.mock.calls[0]?.[0];
    if (next === undefined) throw new Error("no document");
    expect(outlineOf(next, { ...VIEW, kind: "key", index: 0 })).toEqual({
      kind: "ring",
      ring: [
        [101, 601],
        [181, 601],
        [181, 651],
      ],
    });
    expect(onClose).toHaveBeenCalled();
  });

  it("leaves everything as it was on Cancel", async () => {
    const { onImport, onClose, user } = open(() => Promise.resolve(answer()));
    const dialog = screen.getByRole("dialog");
    await user.upload(within(dialog).getByLabelText("SVG drawing"), svgFile());
    await within(dialog).findByRole("heading", { name: "Replaced (1)" });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalled();
    expect(onImport).not.toHaveBeenCalled();
  });

  it("says a drawing refused as a whole in the core's words, with nothing to import", async () => {
    const { user } = open(() => Promise.reject(new Error("the SVG is 1200 × 1960; the picture is 600 × 1000")));
    const dialog = screen.getByRole("dialog");
    await user.upload(within(dialog).getByLabelText("SVG drawing"), svgFile());
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "keys.svg: the SVG is 1200 × 1960; the picture is 600 × 1000",
    );
    expect(within(dialog).getByRole("button", { name: "Import" })).toBeDisabled();
  });
});
