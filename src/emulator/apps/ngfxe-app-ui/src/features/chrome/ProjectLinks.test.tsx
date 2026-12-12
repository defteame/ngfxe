// SPDX-License-Identifier: MPL-2.0
// The web app's links in its top bars: Guide, Privacy, the website where the environment names one, the source on
// GitHub and *Try other emulators*, each with its sign and name; what a narrow bar leaves out; Guide, Privacy and *Try
// other emulators* in the desktop app.

import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { EnvFile } from "@ngfxe/core";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { REPOSITORY } from "@ngfxe/brand/project";
import { resolveFlags, setPage } from "../../core/flags";
import { EMULATORS_WORDS } from "../../model/emulators/words";
import { renderIn, started, type Harness } from "../../test/harness";
import { ProjectLinks } from "./ProjectLinks";

/** The links as the bar shows them (the app's tooltips' provider round them). */
const links = (h: Harness, away?: string, siteAway?: string) =>
  renderIn(
    h,
    <TooltipProvider>
      <ProjectLinks away={away} siteAway={siteAway} />
    </TooltipProvider>,
  );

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
  it("are Guide, Privacy, the website (same tab), the source on GitHub (a new tab) and Try other emulators (a dialog) where the environment names a site", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h);
    const order = [...document.querySelectorAll("[data-project-link]")].map((x) => x.getAttribute("data-project-link"));
    expect(order).toEqual(["guide", "privacy", "site", "source", "emulators"]);
    // *Try other emulators*: its sign and its words, a button (its dialog of links, no address of its own), a finger's
    // 44-px target, its word gone where the others' names go
    const emulators = screen.getByRole("button", { name: "Try other emulators" });
    expect(EMULATORS_WORDS).toBe("Try other emulators");
    expect(emulators).toHaveTextContent(/^Try other emulators$/);
    expect(emulators).not.toHaveAttribute("href");
    // lucide's Users: other people's projects
    expect(emulators.querySelector("svg")).toHaveClass("lucide-users");
    expect(emulators.querySelector("span")?.className).toBe("");
    expect(emulators).toHaveClass("min-h-control-sm", "min-w-control-sm");
    expect(screen.queryByRole("link", { name: /DCT-3/ })).toBeNull();
    await userEvent.click(emulators);
    expect(h.store.getState().dialog).toBe("emulators");
    h.store.getState().closeDialog();
    const site = screen.getByRole("link", { name: "dev.ngfxe.com" });
    expect(site).toHaveAttribute("href", "https://dev.ngfxe.com");
    expect(site).not.toHaveAttribute("target");
    expect(site).toHaveTextContent("dev.ngfxe.com");
    const source = screen.getByRole("link", { name: "GitHub" });
    expect(source).toHaveAttribute("href", REPOSITORY);
    expect(source).toHaveAttribute("target", "_blank");
    expect(source).toHaveAttribute("rel", "noreferrer");
    // their names shown unless the bar that holds them has no room (`./HomeBar.tsx` says where); a finger's 44-px
    // target
    expect(source.querySelector("span")?.className).toBe("");
    expect(source).toHaveClass("min-h-control-sm", "min-w-control-sm");
    // Privacy: its sign and its word, the word gone where the others' names go, a finger's 44-px target; it opens the
    // notice's words
    const privacy = screen.getByRole("button", { name: "Privacy" });
    expect(privacy).toHaveTextContent(/^Privacy$/);
    expect(privacy.querySelector("svg")).not.toBeNull();
    expect(privacy.querySelector("span")?.className).toBe("");
    expect(privacy).toHaveClass("min-h-control-sm", "min-w-control-sm");
    await userEvent.click(privacy);
    expect(h.store.getState().dialog).toBe("privacy");
    // Guide: its sign and its word, named as the dialog it opens (its tooltip where the word is gone), a finger's
    // 44-px target
    const guide = screen.getByRole("button", { name: "Quick guide" });
    expect(guide).toHaveTextContent(/^Guide$/);
    expect(guide.querySelector("svg")).not.toBeNull();
    expect(guide.querySelector("span")?.className).toBe("");
    expect(guide).toHaveClass("min-h-control-sm", "min-w-control-sm");
    await userEvent.click(guide);
    expect(h.store.getState().dialog).toBe("guide");
  });

  it("leave Privacy in plain view where a narrow bar has no room for the website and the source", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h, "max-[28.5rem]:hidden");
    const away = document.querySelector("[data-project-away]");
    expect(away).toHaveClass("max-[28.5rem]:hidden");
    expect(away).toContainElement(screen.getByRole("link", { name: "dev.ngfxe.com" }));
    expect(away).toContainElement(screen.getByRole("button", { name: "Try other emulators" }));
    expect(away).not.toContainElement(screen.getByRole("button", { name: "Privacy" }));
    expect(away).not.toContainElement(screen.getByRole("button", { name: "Quick guide" }));
  });

  it("leave Guide out by the bar's own classes where it has no room (a running phone's narrower bar)", async () => {
    const h = await started();
    renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks guideAway="@max-4xl:hidden" />
      </TooltipProvider>,
    );
    expect(screen.getByRole("button", { name: "Quick guide" })).toHaveClass("@max-4xl:hidden");
    expect(screen.getByRole("button", { name: "Privacy" })).not.toHaveClass("@max-4xl:hidden");
  });

  it("let Try other emulators' name give way by classes of its own where the bar asks (a running phone's), else as the others'", async () => {
    const h = await started();
    const word = (name: string) => screen.getByRole("button", { name }).querySelector("[data-bar-word]");
    const { unmount } = renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks named="@max-7xl:hidden" emulatorsNamed="@max-[108rem]:hidden" />
      </TooltipProvider>,
    );
    expect(word("Try other emulators")).toHaveClass("@max-[108rem]:hidden");
    expect(word("Try other emulators")).not.toHaveClass("@max-7xl:hidden");
    expect(word("Privacy")).toHaveClass("@max-7xl:hidden");
    unmount();
    renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks named="hidden" />
      </TooltipProvider>,
    );
    expect(word("Try other emulators")).toHaveClass("hidden");
  });

  it("leave the website alone to the wordmark where Home's bar is narrowest", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    links(h, undefined, "max-[22.5rem]:hidden");
    expect(screen.getByRole("link", { name: "dev.ngfxe.com" })).toHaveClass("max-[22.5rem]:hidden");
    expect(screen.getByRole("link", { name: "GitHub" })).not.toHaveClass("max-[22.5rem]:hidden");
  });

  it("are Guide, Privacy, the source and Try other emulators where no site is named, and Guide, Privacy and Try other emulators in the desktop app", async () => {
    const h = await started();
    const { unmount } = links(h);
    expect(
      [...document.querySelectorAll("[data-project-link]")].map((l) => l.getAttribute("data-project-link")),
    ).toEqual(["guide", "privacy", "source", "emulators"]);
    unmount();
    setPage(dev, resolveFlags("", dev, null));
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    links(h);
    expect(
      [...document.querySelectorAll("[data-project-link]")].map((l) => l.getAttribute("data-project-link")),
    ).toEqual(["guide", "privacy", "emulators"]);
    // its dialog's links open in the system's browser (`../emulators/OtherEmulatorsDialog.test.tsx`)
    await userEvent.click(screen.getByRole("button", { name: "Try other emulators" }));
    expect(h.store.getState().dialog).toBe("emulators");
    await userEvent.click(screen.getByRole("button", { name: "Privacy" }));
    expect(h.store.getState().dialog).toBe("privacy");
  });

  it("stand between rules: the one before them unless hidden, the one after only where asked", async () => {
    const h = await started();
    const rules = () =>
      [...document.querySelectorAll('[data-project-links] > [data-slot="separator"]')].map((r) =>
        r.classList.contains("hidden") ? "hidden" : "shown",
      );
    const { unmount } = renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks />
      </TooltipProvider>,
    );
    expect(rules()).toEqual(["shown"]);
    unmount();
    renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks rule="hidden" after="" />
      </TooltipProvider>,
    );
    expect(rules()).toEqual(["hidden", "shown"]);
  });

  it("leave Privacy out where asked to, and Guide and Try other emulators in the desktop app then", async () => {
    setPage(dev, resolveFlags("", dev, null));
    const h = await started();
    const ids = () =>
      [...document.querySelectorAll("[data-project-link]")].map((l) => l.getAttribute("data-project-link"));
    const { unmount } = renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks privacy={false} />
      </TooltipProvider>,
    );
    expect(ids()).toEqual(["guide", "site", "source", "emulators"]);
    unmount();
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const desktop = renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks privacy={false} />
      </TooltipProvider>,
    );
    expect(ids()).toEqual(["guide", "emulators"]);
    desktop.unmount();
    // the guide gone too (a bar with no room): *Try other emulators* alone, which the bar's own classes hide where it
    // has no room for it either
    renderIn(
      h,
      <TooltipProvider>
        <ProjectLinks privacy={false} guide={false} away="hidden" />
      </TooltipProvider>,
    );
    expect(ids()).toEqual(["emulators"]);
    expect(document.querySelector("[data-project-away]")).toHaveClass("hidden");
  });
});
