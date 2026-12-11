// SPDX-License-Identifier: MPL-2.0
// The way back to the landing site from a hosted app: the name links to the environment's `site` in the same tab, as
// does Help's last item while a phone runs; neither where the environment names no site (a local build, the desktop
// app).

import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { PHONE_VOTE, ROADMAP_URL } from "@ngfxe/brand/project";
import type { EnvFile } from "@ngfxe/core";
import { App } from "../../app/App";
import { resolveFlags, setPage } from "../../core/flags";
import { renderIn, running, started } from "../../test/harness";
import { EMULATORS_WORDS } from "../../model/emulators/words";
import { ROADMAP_WORDS, VOTE_WORDS } from "../../model/vote/words";
import { Brand } from "./Brand";

const env = (site?: string): EnvFile => ({
  schema: "ngfxe.env/1",
  env: "prod",
  public: false,
  overrides: "listed",
  ...(site === undefined ? {} : { site }),
});

function hosted(site?: string): void {
  const e = env(site);
  setPage(e, resolveFlags("", e, null));
}

afterEach(() => {
  setPage(null, resolveFlags("", null, null));
});

describe("the way back to the landing site", () => {
  it("is the name, a link to the site in the same tab, where the environment names one", () => {
    hosted("https://ngfxe.com");
    render(<Brand />);
    const link = screen.getByRole("link", { name: "ngfxe's website, ngfxe.com" });
    expect(link).toHaveAttribute("href", "https://ngfxe.com");
    expect(link).not.toHaveAttribute("target");
    expect(link.textContent).toBe("ngfxe");
  });

  it("shows the name as the wordmark, 2-px cells, the name itself in text for a screen reader", () => {
    hosted();
    const { container } = render(<Brand />);
    const mark = container.querySelector("svg[data-wordmark]");
    expect(mark).toHaveAttribute("aria-hidden", "true");
    expect(mark).toHaveClass("h-4", "w-[54px]");
    expect(screen.getByText("ngfxe")).toHaveClass("sr-only");
  });

  it("shows the word on every window, no mark beside it; the overrides' badge its sign alone below 1280 px", () => {
    hosted("https://ngfxe.com"); // prod, no override: no badge
    const { container, unmount } = render(<Brand />);
    expect(container.querySelector("svg[data-mark]")).toBeNull();
    const word = container.querySelector("svg[data-wordmark]");
    expect(word?.getAttribute("class")).not.toMatch(/hidden/);
    unmount();
    // local, with an override in the address: both badges, the word still there, the overrides' word for a screen
    // reader alone on a narrow window, its sign in its place
    const local: EnvFile = { ...env(), env: "local", overrides: "any" };
    setPage(local, resolveFlags("?core=mock", local, null));
    const two = render(<Brand />);
    expect(two.container.querySelector("svg[data-wordmark]")?.getAttribute("class")).not.toMatch(/hidden/);
    expect(screen.getByText("LOCAL")).toBeTruthy();
    expect(screen.getByText("Overrides")).toHaveClass("@max-7xl/page:sr-only");
    expect(screen.getByText("Overrides").parentElement?.querySelector("svg")).toHaveClass("@7xl/page:hidden");
  });

  it("is not there where the environment names no site, or there is none", () => {
    hosted();
    const { unmount } = render(<Brand />);
    expect(screen.queryByRole("link")).toBeNull();
    expect(screen.getByText("ngfxe")).toBeInTheDocument();
    unmount();
    setPage(null, resolveFlags("", null, null));
    render(<Brand />);
    expect(screen.queryByRole("link")).toBeNull();
  });

  it("is in Help while a phone runs, only where there is a site; the source on GitHub after it", async () => {
    for (const site of ["https://dev.ngfxe.com", undefined]) {
      hosted(site);
      const h = await started();
      const { unmount } = renderIn(h, <App />);
      await act(async () => {
        await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
      });
      await act(async () => {
        await running(h);
      });
      const user = userEvent.setup();
      await user.click(screen.getByRole("menuitem", { name: "Help" }));
      const items = screen.getAllByRole("menuitem").filter((i) => i.closest('[role="menu"]'));
      // *Try other emulators* last (its dialog, no address), the roadmap and the vote for the next phone before it, each
      // in a new tab; the source on GitHub before them in a browser, in a new tab too; the website before that where
      // there is a site
      const emulators = items.at(-1);
      expect(emulators?.textContent).toBe(EMULATORS_WORDS);
      expect(emulators).not.toHaveAttribute("href");
      const roadmap = items.at(-2);
      expect(roadmap?.textContent).toBe(ROADMAP_WORDS);
      expect(roadmap).toHaveAttribute("href", ROADMAP_URL);
      expect(roadmap).toHaveAttribute("target", "_blank");
      const vote = items.at(-3);
      expect(vote?.textContent).toBe(VOTE_WORDS);
      expect(vote).toHaveAttribute("href", PHONE_VOTE);
      expect(vote).toHaveAttribute("target", "_blank");
      const last = items.at(-4);
      expect(last?.textContent).toBe("GitHub");
      expect(last).toHaveAttribute("target", "_blank");
      // one group, the project's pages: no line between them
      expect(emulators?.previousElementSibling).toBe(roadmap);
      expect(roadmap?.previousElementSibling).toBe(vote);
      expect(vote?.previousElementSibling).toBe(last);
      const website = items.at(-5);
      if (site === undefined) {
        expect(website?.textContent).toBe("Credits and licences");
        expect(document.querySelector('[role="menu"] a[data-site-link]')).toBeNull();
      } else {
        expect(website?.textContent).toBe("Website");
        expect(website).toHaveAttribute("href", site);
      }
      await user.keyboard("{Escape}");
      unmount();
    }
  });
});
