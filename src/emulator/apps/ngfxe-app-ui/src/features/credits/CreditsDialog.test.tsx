// SPDX-License-Identifier: MPL-2.0
// Credits and notices: the README's thanks (its acknowledgements' tables, generated), the music's credits from the
// manifest, whose the skins' pictures are (their credit, licence or terms and sources, from the library) and the
// lettering (the fonts of the looks the build carries), the software's licence and notices beside the page (in the
// desktop app *Show the files*, its folder), and that ngfxe is not affiliated with Nokia.

import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { REPOSITORY } from "@ngfxe/brand/project";
import { ANDROID_SHELL } from "@ngfxe/host-web/transport";
import userEvent from "@testing-library/user-event";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";
import { App } from "../../app/App";
import { createMockCore, DEMO_SKIN } from "../../core/mock";
import { renderIn, started } from "../../test/harness";
import { ThemeMenu } from "../theme";
import { CreditsDialog } from "./CreditsDialog";
import { letteringWords } from "./lettering";

/** The element, or the test fails here. */
function must<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("not found");
  return value;
}

describe("Credits and notices", () => {
  it("thanks the README's sources, credits the music, the pictures and the lettering, and points at the licence and the notices", async () => {
    const h = await started();
    renderIn(h, <CreditsDialog />);
    act(() => {
      h.store.getState().openDialog("credits");
    });
    const dialog = screen.getByRole("dialog", { name: "Credits and notices" });
    // its text takes the keyboard as it opens, not Copy credits
    await waitFor(() => {
      expect(document.activeElement).toBe(dialog.querySelector("[data-credits-text]"));
    });
    const music = screen.getByRole("region", { name: "Music" });
    expect(music.textContent).toContain("Kevin MacLeod");
    expect(music.textContent).toContain("Licensed under Creative Commons: By Attribution 4.0 License");
    // the contributors, in the README's words, each link a link out
    const contributors = screen.getByRole("region", { name: "Contributors" });
    expect(contributors.textContent).toContain("Nokia 8310 support was contributed by djr-747 (pull request #110).");
    expect(within(contributors).getByRole("link", { name: "pull request #110" })).toHaveAttribute(
      "href",
      "https://github.com/defteame/ngfxe/pull/110",
    );
    // the contributor's link and hyphenated name each kept on one line
    expect(within(contributors).getByRole("link", { name: "pull request #110" })).toHaveClass("whitespace-nowrap");
    expect(within(contributors).getByText("djr-747")).toHaveClass("whitespace-nowrap");
    // a link with brackets right beside it takes its ring on its words' edge, clear of them; one among words, apart
    const EDGE = "focus-visible:outline-offset-(--focus-offset)";
    const APART = "focus-visible:outline-offset-(--focus-offset-apart)";
    const pr = within(contributors).getByRole("link", { name: "pull request #110" });
    expect(pr).toHaveClass(EDGE);
    expect(pr).not.toHaveClass(APART);
    // the README's acknowledgements: each table under its heading and the README's words before it, a line for each
    // source, each linked
    const thanksPart = screen.getByRole("region", { name: "Thanks" });
    expect([...thanksPart.querySelectorAll("[data-thanks]")].map((p) => p.getAttribute("data-thanks"))).toEqual([
      "Code and data in ngfxe",
      "Tests and tools",
      "Knowledge and ideas",
      "Libraries",
    ]);
    const knowledge = must(thanksPart.querySelector<HTMLElement>('[data-thanks="Knowledge and ideas"]'));
    expect(knowledge.querySelector("p")?.textContent).toBe(
      "Knowledge and ideas: Read for facts or ideas; no code of theirs is in ngfxe.",
    );
    expect(within(knowledge).getAllByRole("listitem").length).toBeGreaterThan(10);
    // a row that wraps stands in from its first line; a hyphenated word is never split
    for (const row of within(knowledge).getAllByRole("listitem")) expect(row).toHaveClass("pl-4", "-indent-4");
    expect(within(thanksPart).getByText("64-bit")).toHaveClass("whitespace-nowrap");
    expect(within(thanksPart).getByRole("link", { name: "mGBA" })).toHaveClass(APART);
    expect(within(thanksPart).getByRole("link", { name: "incompetech.com" })).toHaveClass(EDGE);
    expect(within(thanksPart).getByText("THIRD-PARTY-NOTICES.txt,")).toHaveClass("whitespace-nowrap");
    expect(thanksPart.querySelector('[data-thanks="Libraries"] p')?.textContent).toContain("THIRD-PARTY-NOTICES.txt");
    expect(within(thanksPart).getByRole("link", { name: "mGBA" })).toHaveAttribute("href", "https://mgba.io");
    expect(within(thanksPart).getByRole("link", { name: "mGBA" })).toHaveAttribute("target", "_blank");
    expect(within(thanksPart).getByRole("link", { name: "the acknowledgements in the README" })).toHaveAttribute(
      "href",
      `${REPOSITORY}#acknowledgements`,
    );
    // the skins' pictures, from the library: each package's credit with its licence
    const pictures = screen.getByRole("region", { name: "Pictures and lettering" });
    await waitFor(() => {
      expect(pictures.querySelector('[data-credits-skin="Demo Phone"]')?.textContent).toBe(
        "Demo Phone: the demo core, 2026 · CC0-1.0",
      );
    });
    expect(within(pictures).getByRole("link", { name: "CC0-1.0" })).toHaveAttribute(
      "href",
      "https://creativecommons.org/publicdomain/zero/1.0/",
    );
    expect(screen.getByRole("link", { name: "ngfxe's repository" })).toHaveAttribute("href", REPOSITORY);
    // each piece's attribution in the author's lines, a wrapped one standing in
    const block = must(screen.getByRole("region", { name: "Music" }).querySelector('[data-slot="code-block"]'));
    expect([...block.children].map((line) => line.textContent)).toEqual([
      expect.stringContaining("Kevin MacLeod"),
      expect.stringContaining("Licensed under"),
      expect.stringContaining("creativecommons.org"),
    ]);
    for (const line of block.children) expect(line).toHaveClass("block", "pl-4", "-indent-4");
    // the music's uses each a sentence's continuation after its dash
    const uses = [...screen.getByRole("region", { name: "Music" }).querySelectorAll("li")].map((li) => li.textContent);
    expect(uses.length).toBeGreaterThan(0);
    expect(uses.filter((u) => /— \p{Lu}/u.test(u))).toEqual([]);
    expect(screen.getByRole("link", { name: "the third-party notices" })).toHaveAttribute(
      "href",
      "THIRD-PARTY-NOTICES.txt",
    );
    expect(screen.getByRole("link", { name: "its licence" })).toHaveAttribute("href", "LICENSE.txt");
    // no button for the program's folder in a browser
    expect(screen.queryByRole("button", { name: "Show the files" })).toBeNull();
    // no part for the registry's flash images
    expect(screen.queryByRole("region", { name: "Flash images" })).toBeNull();
    expect(screen.getByText(/Not affiliated with Nokia/)).toBeInTheDocument();
  });

  it("shows a notice over the credits in the Android app, whose page has no tab for it", async () => {
    const words = Array.from({ length: 450 }, (_, i) => `line ${String(i + 1)}`).join("\n");
    const asked: string[] = [];
    vi.stubGlobal(ANDROID_SHELL, {});
    vi.stubGlobal("fetch", (file: string) => {
      asked.push(file);
      return Promise.resolve(
        new Response(file === "NOTICE.txt" ? null : words, { status: file === "NOTICE.txt" ? 404 : 200 }),
      );
    });
    try {
      const h = await started();
      renderIn(h, <CreditsDialog />);
      act(() => {
        h.store.getState().openDialog("credits");
      });
      const user = userEvent.setup();
      await user.click(screen.getByRole("link", { name: "the third-party notices" }));
      const dialog = await screen.findByRole("dialog", { name: "Third-party notices" });
      await waitFor(() => {
        expect(dialog.querySelectorAll("pre")).toHaveLength(3);
      });
      expect([...dialog.querySelectorAll("pre")].map((p) => p.textContent).join("\n")).toBe(words);
      // closed, the credits are there as before; a file that is not there is said
      await user.keyboard("{Escape}");
      await user.click(await screen.findByRole("link", { name: "ngfxe's notice" }));
      expect(await screen.findByRole("alert")).toHaveTextContent("NOTICE.txt is not here (404).");
      expect(asked).toEqual(["THIRD-PARTY-NOTICES.txt", "NOTICE.txt"]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("puts the press pictures under their terms, each terms once, the packages in Start new's order, unknown terms said so", async () => {
    const h = await started();
    const pressPicture = (year: number, terms: string, page: string) => ({
      credit: `Nokia press image, ${String(year)}`,
      terms,
      sources: [{ url: `http://press.example/${page}.jpg`, archive: `https://archive.example/${page}` }],
    });
    act(() => {
      h.store.setState({
        skins: {
          packages: [
            {
              ...DEMO_SKIN,
              id: "one",
              title: "Nokia 6220",
              pictures: [pressPicture(2003, "Press Use Only.", "a"), pressPicture(2003, "Press Use Only.", "d")],
            },
            {
              ...DEMO_SKIN,
              id: "two",
              title: "Nokia 3220",
              pictures: [
                pressPicture(2005, "Not known: the press kit was archived without its terms", "b"),
                pressPicture(2003, "Press Use Only.", "c"),
              ],
            },
          ],
          drafts: [],
          used: 0,
          notices: [],
        },
      });
    });
    renderIn(h, <CreditsDialog />);
    act(() => {
      h.store.getState().openDialog("credits");
    });
    const pictures = screen.getByRole("region", { name: "Pictures and lettering" });
    const said = (group: string) => {
      const g = must(pictures.querySelector(`[data-credits-group="${group}"]`));
      return [g.querySelector("p")?.textContent, ...[...g.querySelectorAll("li")].map((li) => li.textContent)];
    };
    // the publisher's words once, quoted, over the pictures on them: the 3220 before the 6220, as Start new has them;
    // "press" said once a line
    expect(said("terms")).toEqual([
      "Press pictures, on their publisher's terms: “Press Use Only.”",
      "Nokia 3220: Nokia press image, 2003 · source",
      "Nokia 6220: Nokia press image, 2003 · sources:12",
    ]);
    // the 3220's other picture under its own terms, not known: said as a sentence, one colon
    expect(said("unknown")).toEqual([
      "Press pictures with terms not known: the press kit was archived without its terms.",
      "Nokia 3220: Nokia press image, 2005 · source",
    ]);
    expect(within(pictures).getAllByRole("link", { name: "source" })[0]).toHaveAttribute(
      "href",
      "https://archive.example/c",
    );
    // several sources: numbered, held on one line, each number a box a finger can hit
    const numbers = within(pictures).getAllByRole("link", { name: /^\d$/ });
    expect(numbers.map((n) => n.getAttribute("href"))).toEqual([
      "https://archive.example/a",
      "https://archive.example/d",
    ]);
    for (const n of numbers) expect(n).toHaveClass("inline-block", "min-w-6", "indent-0", "after:inset-x-0");
    // each picture row stands in where it wraps
    for (const row of pictures.querySelectorAll("li")) expect(row).toHaveClass("pl-4", "-indent-4");
    expect(numbers[0]?.parentElement).toHaveClass("whitespace-nowrap");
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

  it("in the desktop app, says the notices are beside the program and shows its folder", async () => {
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    try {
      const openFolder = vi.fn();
      const h = await started({}, Object.assign(createMockCore({}), { openFolder }));
      renderIn(h, <CreditsDialog />);
      act(() => {
        h.store.getState().openDialog("credits");
      });
      expect(screen.getByRole("region", { name: "Software" }).textContent).toContain(
        "LICENSE.txt, NOTICE.txt and THIRD-PARTY-NOTICES.txt, beside the program.",
      );
      expect(screen.queryByRole("link", { name: "the third-party notices" })).toBeNull();
      await userEvent.click(screen.getByRole("button", { name: "Show the files" }));
      expect(openFolder).toHaveBeenCalledWith("program:");
    } finally {
      delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
    }
  });

  it("gives the keyboard back to the bar's Credits that opened it", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    const user = userEvent.setup();
    const button = within(screen.getByRole("banner")).getByRole("button", { name: "Credits and notices" });
    await user.click(button);
    const dialog = await screen.findByRole("dialog", { name: "Credits and notices" });
    await waitFor(() => {
      expect(document.activeElement).toBe(dialog.querySelector("[data-credits-text]"));
    });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().dialog).toBeNull();
    await waitFor(() => {
      expect(document.activeElement).toBe(button);
    });
  });

  it("opens from the Settings menu where a bar has no room, and gives the keyboard back to the menu's button", async () => {
    const h = await started();
    renderIn(
      h,
      <ThemeProvider>
        <TooltipProvider>
          <ThemeMenu links={{ guide: false, credits: true, site: null, source: false, emulators: false }} />
          <CreditsDialog />
        </TooltipProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    const settings = screen.getByRole("button", { name: "Settings" });
    await user.click(settings);
    const menu = await screen.findByRole("menu");
    await user.click(within(menu).getByRole("menuitem", { name: "Credits and notices" }));
    await screen.findByRole("dialog", { name: "Credits and notices" });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(settings);
    });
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
    // the wordmark's letters with the terms their font is offered on (`LICENSING.md`)
    expect(await lettering()).toContain(
      "Wordmark: “Nokia Cellphone FC” by Zeh Fernando, marked “100% Free” on its dafont page.",
    );
  });

  it("lists the fonts as a sentence does", () => {
    expect(letteringWords(["One"])).toBe("Text: One, under the SIL Open Font License 1.1.");
    expect(letteringWords(["One", "Two", "Three"])).toBe(
      "Text: One, Two and Three, each under the SIL Open Font License 1.1.",
    );
  });
});
