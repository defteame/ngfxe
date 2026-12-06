// SPDX-License-Identifier: MPL-2.0
// *Replace picture…* (`./ReplacePicture.tsx`): a photo or an SVG drawing picked, its size read from the file; files
// refused in words as the core refuses them on saving, with the fix said; Replace off until the new picture has a
// credit.

import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { docOf, viewAt, type SkinDoc } from "../../model/skin-edit/document";
import { testPackage } from "../../test/skinDoc";
import { ReplacePicture } from "./ReplacePicture";

const VIEW = { look: 0, view: 0 };

/** A raster picture's size as the stub decodes it. */
type Sized = (file: File) => Promise<readonly [number, number]>;

function open(rasterSize = vi.fn<Sized>(() => Promise.resolve([640, 1000]))) {
  const doc = docOf(testPackage());
  const onReplace = vi.fn<(d: SkinDoc) => void>();
  const onClose = vi.fn();
  render(<ReplacePicture doc={doc} view={VIEW} rasterSize={rasterSize} onReplace={onReplace} onClose={onClose} />);
  return { doc, onReplace, onClose, rasterSize, user: userEvent.setup(), dialog: screen.getByRole("dialog") };
}

describe("Replace picture", () => {
  it("takes an SVG drawing, its size its viewBox, and replaces the picture with the rights typed alone", async () => {
    const { onReplace, onClose, user, dialog } = open();
    expect(within(dialog).getByRole("button", { name: "Replace" })).toBeDisabled();
    const svg = new File(
      ['<svg xmlns="http://www.w3.org/2000/svg" width="600" height="1000" viewBox="0 0 600 1000"></svg>'],
      "drawn.svg",
      {
        type: "image/svg+xml",
      },
    );
    await user.upload(within(dialog).getByLabelText("Picture"), svg);
    expect(await within(dialog).findByRole("status")).toHaveTextContent("drawn.svg: a drawing, 600 × 1000");
    // no credit yet: Replace stays off
    expect(within(dialog).getByRole("button", { name: "Replace" })).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Credit"), "Me, 2026");
    await user.selectOptions(within(dialog).getByLabelText("Licence"), "CC0-1.0");
    await user.type(within(dialog).getByLabelText("Source"), "https://example.org/drawn.svg");
    await user.click(within(dialog).getByRole("button", { name: "Replace" }));
    const next = onReplace.mock.calls[0]?.[0];
    if (next === undefined) throw new Error("not replaced");
    expect(viewAt(next, VIEW)?.picture).toEqual({
      file: "silver-front-open.svg",
      credit: "Me, 2026",
      licence: "CC0-1.0",
      sources: [{ url: "https://example.org/drawn.svg" }],
    });
    expect(next.pictures.get("silver-front-open.svg")?.size).toEqual([600, 1000]);
    expect(onClose).toHaveBeenCalled();
  });

  it("reads a photo's size by decoding it, and refuses what is no picture of the format's, in words", async () => {
    const { user, dialog, rasterSize } = open(vi.fn<Sized>(() => Promise.resolve([20000, 10])));
    await user.upload(within(dialog).getByLabelText("Picture"), new File([new Uint8Array([1])], "big.png"));
    expect(rasterSize).toHaveBeenCalled();
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "big.png: the picture is 20000 × 10 pixels: at most 16384 per side",
    );
    await user.upload(within(dialog).getByLabelText("Picture"), new File(["<svg>"], "plain.svg"));
    expect(await within(dialog).findByText(/plain.svg: the drawing gives no viewBox/)).toBeInTheDocument();
    // a drawing sized in millimetres: refused as the core would refuse it on saving, and what to do said
    await user.upload(
      within(dialog).getByLabelText("Picture"),
      new File(['<svg width="165.1mm" height="270mm" viewBox="0 0 624 1020"></svg>'], "inked.svg"),
    );
    expect(
      await within(dialog).findByText(
        "inked.svg: the drawing gives its root the width `165.1mm`: an SVG picture's width is its viewBox's, 624 (or " +
          "`624px`); give the drawing a width and height equal to its viewBox",
      ),
    ).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Replace" })).toBeDisabled();
  });

  it("takes a photo of the format's size, and leaves everything on Cancel", async () => {
    const { user, dialog, onReplace, onClose } = open();
    await user.upload(within(dialog).getByLabelText("Picture"), new File([new Uint8Array([1, 2])], "shot.webp"));
    expect(await within(dialog).findByRole("status")).toHaveTextContent("shot.webp: a photo, 640 × 1000");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalled();
    expect(onReplace).not.toHaveBeenCalled();
  });
});
