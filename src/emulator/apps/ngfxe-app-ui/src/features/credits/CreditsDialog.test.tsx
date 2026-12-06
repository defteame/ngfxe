// SPDX-License-Identifier: MPL-2.0
// Credits and licences: the music's credits from the manifest, whose the pictures and the lettering are (the fonts of
// the looks the build carries), the software's licence and notices beside the page, and that ngfxe is not affiliated
// with Nokia.

import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { REPOSITORY } from "@ngfxe/brand/project";
import { renderIn, started } from "../../test/harness";
import { CreditsDialog } from "./CreditsDialog";
import { letteringWords } from "./lettering";

describe("Credits and licences", () => {
  it("credits the music, the pictures and the lettering, and points at the licence and the notices", async () => {
    const h = await started();
    renderIn(h, <CreditsDialog />);
    act(() => {
      h.store.getState().openDialog("credits");
    });
    const dialog = screen.getByRole("dialog", { name: "Credits and licences" });
    // its text takes the keyboard as it opens, not Copy credits
    await waitFor(() => {
      expect(document.activeElement).toBe(dialog.querySelector("[data-credits-text]"));
    });
    const music = screen.getByRole("region", { name: "Music" });
    expect(music.textContent).toContain("Kevin MacLeod");
    expect(music.textContent).toContain("Licensed under Creative Commons: By Attribution 4.0 License");
    expect(screen.getByRole("region", { name: "Pictures and lettering" }).textContent).toContain(
      "Nokia's press photographs",
    );
    expect(screen.getByRole("link", { name: "its repository" })).toHaveAttribute("href", REPOSITORY);
    expect(screen.getByRole("link", { name: "the third-party notices" })).toHaveAttribute(
      "href",
      "THIRD-PARTY-NOTICES.txt",
    );
    // no part for the registry's flash images
    expect(screen.queryByRole("region", { name: "Flash images" })).toBeNull();
    expect(screen.getByText(/Not affiliated with Nokia/)).toBeInTheDocument();
  });

  it("copies the credits and says so, or says why not where the browser has no clipboard access", async () => {
    const h = await started();
    renderIn(h, <CreditsDialog />);
    act(() => {
      h.store.getState().openDialog("credits");
    });
    const writeText = vi.fn(() => Promise.resolve());
    const clipboard = (value: unknown) => {
      Object.defineProperty(navigator, "clipboard", { value, configurable: true });
    };
    const was = navigator.clipboard;
    clipboard({ writeText });
    await act(async () => {
      screen.getByRole("button", { name: "Copy credits" }).click();
      await Promise.resolve();
    });
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining("Kevin MacLeod"));
    expect(h.store.getState().message).toEqual({ text: "Credits copied", error: false });
    clipboard(undefined);
    act(() => {
      screen.getByRole("button", { name: "Copy credits" }).click();
    });
    expect(h.store.getState().message).toEqual({
      text: "Not copied: this browser has no clipboard access here",
      error: true,
    });
    clipboard(was);
  });

  it("credits the theme's text fonts", async () => {
    const lettering = async () => {
      const h = await started();
      const view = renderIn(h, <CreditsDialog />);
      act(() => {
        h.store.getState().openDialog("credits");
      });
      const words = screen.getByRole("region", { name: "Pictures and lettering" }).textContent;
      view.unmount();
      return words;
    };
    // the one theme's fonts
    expect(await lettering()).toContain("Text: Geist and Geist Mono, each under the SIL Open Font License 1.1.");
  });

  it("lists the fonts as a sentence does", () => {
    expect(letteringWords(["One"])).toBe("Text: One, under the SIL Open Font License 1.1.");
    expect(letteringWords(["One", "Two", "Three"])).toBe(
      "Text: One, Two and Three, each under the SIL Open Font License 1.1.",
    );
  });
});
