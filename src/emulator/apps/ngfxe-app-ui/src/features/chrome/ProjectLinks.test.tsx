// SPDX-License-Identifier: MPL-2.0
// The web app's links in its top bars: Guide, Privacy, Credits, the website where the environment names one, the
// source on GitHub and *Try other projects*, each its words alone, no sign; each giving way whole where the bar says,
// never down to a sign; Guide, Privacy, Credits and *Try other projects* in the desktop app.

import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { EnvFile } from "@ngfxe/core";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { REPOSITORY } from "@ngfxe/brand/project";
import { resolveFlags, setPage } from "../../core/flags";
import { CREDITS_TITLE } from "../../model/credits/words";
import { EMULATORS_WORDS } from "../../model/emulators/words";
import { renderIn, started, type Harness } from "../../test/harness";
import { ProjectLinks, type LinkName } from "./ProjectLinks";

/** The links as the bar shows them (the app's tooltips' provider round them). */
const links = (
  h: Harness,
  props: {
    shown?: Partial<Record<LinkName, boolean>>;
    hidden?: Partial<Record<LinkName, string>>;
    privacy?: boolean;
    rule?: string;
    after?: string;
  } = {},
) =>
  renderIn(
    h,
    <TooltipProvider>
      <ProjectLinks {...props} />
    </TooltipProvider>,
  );

/** The links in the bar, in order, by name. */
const ids = () => [...document.querySelectorAll("[data-project-link]")].map((l) => l.getAttribute("data-project-link"));

const dev: EnvFile = {
  schema: "ngfxe.env/1",
  env: "dev",
  public: false,
  overrides: "listed",
  site: "https://dev.ngfxe.com",
};

afterEach(() => {
  setPage(null, resolveFlags("", null, null));
  delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe("the project's links", () => {
  it("are Guide, Privacy, Credits, the website (same tab), the source on GitHub (a new tab) and Try other projects (a dialog) where the environment names a site", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h);
    expect(ids()).toEqual(["guide", "privacy", "credits", "site", "source", "emulators"]);
    // *Try other projects*: its words, a button (its dialog of links, no address of its own), a finger's 44-px target
    const emulators = screen.getByRole("button", { name: "Try other projects" });
    expect(EMULATORS_WORDS).toBe("Try other projects");
    expect(emulators).toHaveTextContent(/^Try other projects$/);
    expect(emulators).not.toHaveAttribute("href");
    expect(emulators).toHaveClass("min-h-control-sm", "min-w-control-sm");
    expect(screen.queryByRole("link", { name: /DCT-3/ })).toBeNull();
    await userEvent.click(emulators);
    expect(h.store.getState().dialog).toBe("emulators");
    h.store.getState().closeDialog();
    const site = screen.getByRole("link", { name: "dev.ngfxe.com" });
    expect(site).toHaveAttribute("href", "https://dev.ngfxe.com");
    expect(site).not.toHaveAttribute("target");
    expect(site).toHaveTextContent(/^dev\.ngfxe\.com$/);
    const source = screen.getByRole("link", { name: "GitHub" });
    expect(source).toHaveAttribute("href", REPOSITORY);
    expect(source).toHaveAttribute("target", "_blank");
    expect(source).toHaveAttribute("rel", "noreferrer");
    expect(source).toHaveClass("min-h-control-sm", "min-w-control-sm");
    // Privacy: its word, a finger's 44-px target; it opens the notice's words
    const privacy = screen.getByRole("button", { name: "Privacy" });
    expect(privacy).toHaveTextContent(/^Privacy$/);
    expect(privacy).toHaveClass("min-h-control-sm", "min-w-control-sm");
    await userEvent.click(privacy);
    expect(h.store.getState().dialog).toBe("privacy");
    // Credits: its word, named as the dialog it opens (the name holds the word); it opens Credits and notices
    const credits = screen.getByRole("button", { name: CREDITS_TITLE });
    expect(CREDITS_TITLE).toBe("Credits and notices");
    expect(credits).toHaveTextContent(/^Credits$/);
    expect(credits).toHaveClass("min-h-control-sm", "min-w-control-sm");
    await userEvent.click(credits);
    expect(h.store.getState().dialog).toBe("credits");
    // Guide: its word, named as the dialog it opens, a finger's 44-px target
    const guide = screen.getByRole("button", { name: "Quick guide" });
    expect(guide).toHaveTextContent(/^Guide$/);
    expect(guide).toHaveClass("min-h-control-sm", "min-w-control-sm");
    await userEvent.click(guide);
    expect(h.store.getState().dialog).toBe("guide");
  });

  it("are words alone: no link carries a sign, so none can be left a sign alone", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h);
    const all = [...document.querySelectorAll("[data-project-link]")];
    expect(all).toHaveLength(6);
    for (const l of all) {
      expect(l.querySelector("svg")).toBeNull();
      // its words always shown: never hidden by the bar while the link stays
      expect(l.querySelector("[data-bar-word]")?.className).toBe("");
    }
  });

  it("give way whole where the bar measures no room: each it no longer holds is gone, Privacy never", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    const { unmount } = links(h, { shown: { emulators: false, source: false } });
    expect(ids()).toEqual(["guide", "privacy", "credits", "site"]);
    unmount();
    links(h, { shown: { guide: false, credits: false, site: false, source: false, emulators: false } });
    expect(ids()).toEqual(["privacy"]);
  });

  it("give way whole by the bar's own classes where its width has no room (a running phone's bar)", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h, {
      hidden: {
        emulators: "@max-[108rem]:hidden",
        site: "@max-7xl:hidden",
        source: "@max-7xl:hidden",
        credits: "@max-5xl:hidden",
        guide: "@max-4xl:hidden",
      },
    });
    expect(screen.getByRole("button", { name: "Try other projects" })).toHaveClass("@max-[108rem]:hidden");
    expect(screen.getByRole("link", { name: "dev.ngfxe.com" })).toHaveClass("@max-7xl:hidden");
    expect(screen.getByRole("link", { name: "GitHub" })).toHaveClass("@max-7xl:hidden");
    expect(screen.getByRole("button", { name: CREDITS_TITLE })).toHaveClass("@max-5xl:hidden");
    expect(screen.getByRole("button", { name: "Quick guide" })).toHaveClass("@max-4xl:hidden");
    // Privacy never gives way by width
    expect(screen.getByRole("button", { name: "Privacy" }).className).not.toMatch(/hidden/);
  });

  it("leave the website alone to the wordmark where Home's bar is narrowest", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h, { hidden: { site: "max-[22.5rem]:hidden" } });
    expect(screen.getByRole("link", { name: "dev.ngfxe.com" })).toHaveClass("max-[22.5rem]:hidden");
    expect(screen.getByRole("link", { name: "GitHub" })).not.toHaveClass("max-[22.5rem]:hidden");
  });

  it("are Guide, Privacy, Credits, the source and Try other projects where no site is named, and Guide, Privacy, Credits and Try other projects in the desktop app", async () => {
    const h = await started();
    const { unmount } = links(h);
    expect(ids()).toEqual(["guide", "privacy", "credits", "source", "emulators"]);
    unmount();
    setPage(dev, resolveFlags("", dev, null));
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    links(h);
    expect(ids()).toEqual(["guide", "privacy", "credits", "emulators"]);
    // its dialog's links open in the system's browser (`../emulators/OtherEmulatorsDialog.test.tsx`)
    await userEvent.click(screen.getByRole("button", { name: "Try other projects" }));
    expect(h.store.getState().dialog).toBe("emulators");
    await userEvent.click(screen.getByRole("button", { name: "Privacy" }));
    expect(h.store.getState().dialog).toBe("privacy");
    await userEvent.click(screen.getByRole("button", { name: CREDITS_TITLE }));
    expect(h.store.getState().dialog).toBe("credits");
  });

  it("stand between rules: the one before them unless hidden, the one after only where asked", async () => {
    const h = await started();
    const rules = () =>
      [...document.querySelectorAll('[data-project-links] > [data-slot="separator"]')].map((r) =>
        r.classList.contains("hidden") ? "hidden" : "shown",
      );
    const { unmount } = links(h);
    expect(rules()).toEqual(["shown"]);
    unmount();
    links(h, { rule: "hidden", after: "" });
    expect(rules()).toEqual(["hidden", "shown"]);
  });

  it("leave Privacy out where asked to, and Guide, Credits and Try other projects in the desktop app then", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    const { unmount } = links(h, { privacy: false });
    expect(ids()).toEqual(["guide", "credits", "site", "source", "emulators"]);
    unmount();
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    links(h, { privacy: false });
    expect(ids()).toEqual(["guide", "credits", "emulators"]);
  });
});
