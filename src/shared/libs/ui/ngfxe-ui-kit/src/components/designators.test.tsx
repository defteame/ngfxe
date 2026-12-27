// SPDX-License-Identifier: MPL-2.0
// A model's designator is never broken at its hyphen where a message names it (`./designators.tsx`): each is drawn in a
// span that does not wrap, the words themselves as written, in a toast as anywhere else.

import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { keepDesignators } from "./designators";
import { notify, Toaster } from "./sonner";

/** The refusal of a model this version leaves out, as the import says it. */
const HELD_BACK =
  "final.nor not imported: This is the Nokia 6230's flash image (RH-12). The 6230 isn't available in this version of ngfxe yet.";

afterEach(cleanup);

describe("a model's designator in a message", () => {
  it("is kept whole in a span that does not wrap, the words as written", () => {
    const { container } = render(<p>{keepDesignators(HELD_BACK)}</p>);
    const kept = [...container.querySelectorAll("[data-designator]")];
    expect(kept.map((s) => [s.textContent, s.className])).toEqual([["RH-12", "whitespace-nowrap"]]);
    expect(container.textContent).toBe(HELD_BACK);
  });

  it("is each one kept, whatever its shape, and words that name none stay as they are", () => {
    const { container } = render(<p>{keepDesignators("Nokia 7250i (NHL-4JX), Nokia 5140 (NPL-5), RM-37 04.40")}</p>);
    expect([...container.querySelectorAll("[data-designator]")].map((s) => s.textContent)).toEqual([
      "NHL-4JX",
      "NPL-5",
      "RM-37",
    ]);
    expect(keepDesignators("1 flash image imported")).toBe("1 flash image imported");
  });

  it("keeps a hardware revision whole too, never HWID at one line's end and its number at the next one's start", () => {
    const line = "HWID 0660, HWID 0720";
    const { container } = render(<p>{keepDesignators(line)}</p>);
    expect([...container.querySelectorAll("[data-designator]")].map((s) => [s.textContent, s.className])).toEqual([
      ["HWID 0660", "whitespace-nowrap"],
      ["HWID 0720", "whitespace-nowrap"],
    ]);
    expect(container.textContent).toBe(line);
    // an image's row: its revision kept, the rest as written
    const row = render(<p>{keepDesignators("HWID 0660 · NOR and NAND · 25.4 MB")}</p>);
    expect(row.container.querySelector("[data-designator]")?.textContent).toBe("HWID 0660");
    expect(row.container.textContent).toBe("HWID 0660 · NOR and NAND · 25.4 MB");
  });

  it("keeps words that read as one together: never `left` at one line's end and `out` at the next one's start", () => {
    const note = "1 flash image imported · r3/factory.log left out: the factory's own file, not a flash image";
    const { container } = render(<p>{keepDesignators(note)}</p>);
    expect([...container.querySelectorAll("[data-kept]")].map((s) => [s.textContent, s.className])).toEqual([
      ["left out", "whitespace-nowrap"],
    ]);
    expect(container.querySelector("[data-designator]")).toBeNull();
    expect(container.textContent).toBe(note);
    const added = render(<p>{keepDesignators("1 contact, 1 calendar entry and 1 to-do added")}</p>);
    expect(added.container.querySelector("[data-kept]")?.textContent).toBe("to-do");
    expect(added.container.textContent).toBe("1 contact, 1 calendar entry and 1 to-do added");
    // a word that only starts so stays as it is
    expect(keepDesignators("the leftover outlines")).toBe("the leftover outlines");
  });

  it("is kept in a toast", async () => {
    render(<Toaster theme="dark" />);
    act(() => {
      notify.warning(HELD_BACK);
    });
    const span = await screen.findByText("RH-12");
    expect(span.getAttribute("data-designator")).toBe("");
    expect(span.className).toBe("whitespace-nowrap");
    expect(span.closest("[data-sonner-toast]")?.textContent).toContain(HELD_BACK);
  });
});
