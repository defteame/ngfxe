// SPDX-License-Identifier: MPL-2.0
// The privacy notice's card in the phone's view (once, to a browser that has not seen the notice), and the Privacy
// dialog where it is asked for (every top bar, Home's beside its notice; the palette). The desktop app shows no notice or card, and its Privacy says its own words.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { EnvFile } from "@ngfxe/core";
import { noticeText, privacyNotice } from "../../model/privacy/notice";
import { App } from "../../app/App";
import { resolveFlags, setPage } from "../../core/flags";
import { createMockCore } from "../../core/mock";
import { seenKey } from "../../model/privacy/seen";
import { createAppStore } from "../../store/store";
import { fakeDeps, renderIn, running, started, type Harness } from "../../test/harness";

const hosted: EnvFile = {
  schema: "ngfxe.env/1",
  env: "dev",
  public: false,
  overrides: "listed",
  site: "https://dev.ngfxe.com",
  internet: { relay: "https://gw-dev.ngfxe.com/api/internet/v1", wire: 1, cookie: "__Secure-ngfxe_code_dev" },
};

afterEach(() => {
  setPage(null, resolveFlags("", null, null));
});

const KEY = "dies/ab12-0100/r3/final.nor";

/** A started store over this browser's kept preferences. */
async function browser(prefs: Record<string, string> = {}): Promise<Harness> {
  const deps = fakeDeps({ fresh: true });
  for (const [k, v] of Object.entries(prefs)) deps.stored.set(k, v);
  const core = createMockCore({ tickMs: 20 });
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { core, store, deps };
}

/** The app with a phone running, opened before the page was shown (as *Try it* opens one: Home never shown). */
async function phoneFirst(h: Harness) {
  await act(async () => {
    await h.store.getState().powerOn(KEY);
  });
  await act(async () => {
    await running(h);
  });
  return renderIn(h, <App />);
}

const card = () => document.querySelector<HTMLElement>("[data-privacy-card]");

/** The card, which the test has waited for. */
function shownCard(): HTMLElement {
  const c = card();
  if (c === null) throw new Error("no privacy card");
  return c;
}

describe("the privacy notice in the phone's view", () => {
  it("is shown once to a browser that never saw it, closable, the keyboard left where it was", async () => {
    setPage(hosted, resolveFlags("", hosted, null));
    const h = await browser();
    const before = document.activeElement;
    const { unmount } = await phoneFirst(h);
    await waitFor(() => {
      expect(card()).not.toBeNull();
    });
    const c = shownCard();
    expect(c).toHaveAttribute("data-privacy-card", "web");
    expect(within(c).getByRole("heading", { name: "Privacy" })).toBeInTheDocument();
    expect(c).toHaveTextContent("ngfxe runs entirely in this browser:");
    expect(c).toHaveTextContent(
      "A server is used only for the phone's internet (ngfxe's gateway), flash image downloads and anonymous counts " +
        "you turn on.",
    );
    expect(c).not.toHaveTextContent("More info");
    // its one button: ×
    expect(
      within(c)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label")),
    ).toEqual(["Close"]);
    // shown: seen there, and nothing took the keyboard
    expect(h.deps.stored.get(seenKey("phone"))).toBe("seen");
    expect(document.activeElement === before || document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    await userEvent.click(within(c).getByRole("button", { name: "Close" }));
    expect(card()).toBeNull();
    unmount();
    // the next phone view in this browser: nothing
    const h2 = await browser(Object.fromEntries(h.deps.stored));
    await phoneFirst(h2);
    await act(() => new Promise((ok) => setTimeout(ok, 50)));
    expect(card()).toBeNull();
  });

  it("is not shown again unclosed: shown once is seen", async () => {
    const h = await browser();
    const { unmount } = await phoneFirst(h);
    await waitFor(() => {
      expect(card()).not.toBeNull();
    });
    // a browser with no gateway: nothing of one
    expect(card()).toHaveAttribute("data-privacy-card", "local");
    expect(shownCard().textContent).not.toMatch(/gateway/);
    unmount();
    const h2 = await browser(Object.fromEntries(h.deps.stored));
    await phoneFirst(h2);
    await act(() => new Promise((ok) => setTimeout(ok, 50)));
    expect(card()).toBeNull();
  });

  it("is not shown to a browser whose Home showed the notice, collapsed or not, nor one that had Home before", async () => {
    // Home first, then the phone: the page's own way
    const h = await browser();
    renderIn(h, <App />);
    await screen.findByRole("region", { name: "Privacy" });
    // shown a moment: seen
    await waitFor(() => {
      expect(h.deps.stored.get(seenKey("home"))).toBe("seen");
    });
    await act(async () => {
      await h.store.getState().powerOn(KEY);
    });
    await act(async () => {
      await running(h);
    });
    await act(() => new Promise((ok) => setTimeout(ok, 50)));
    expect(card()).toBeNull();
    expect(h.deps.stored.get(seenKey("phone"))).toBeUndefined();
  });

  it.each([
    ["saw it on Home", { "ngfxe.privacy.v3.home": "seen" }, false],
    ["opened Privacy's dialog", { "ngfxe.privacy.v3.dialog": "seen" }, false],
    ["had Home (its gallery's note)", { "ngfxe.home.models": "6" }, false],
    ["saw an older version only", { "ngfxe.privacy.v2.home": "seen", "ngfxe.privacy.v2.phone": "seen" }, true],
  ])("a browser that %s: shown %s", async (_, prefs, shown) => {
    const h = await browser(prefs);
    await phoneFirst(h);
    await act(() => new Promise((ok) => setTimeout(ok, 50)));
    expect(card() !== null).toBe(shown);
  });
});

describe("Privacy where it is asked for", () => {
  it("is among Home's bar's links, beside its notice; a model's page's opens the notice's words, closed by Close", async () => {
    setPage(hosted, resolveFlags("", hosted, null));
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("region", { name: "Privacy" });
    // the page's top bar (a model's page has a header of its own too)
    const bar = () => {
      const b = screen.getAllByRole("banner")[0];
      if (b === undefined) throw new Error("no top bar");
      return b;
    };
    expect([...bar().querySelectorAll("[data-project-link]")].map((x) => x.getAttribute("data-project-link"))).toEqual([
      "guide",
      "privacy",
      "credits",
      "site",
      "source",
      "emulators",
    ]);
    // a model's page shows no notice: Privacy among its bar's links, after Guide, its word alone
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Demo Phone (AB-12)" }));
    await screen.findByRole("heading", { level: 2, name: "Demo Phone" });
    expect(screen.queryByRole("region", { name: "Privacy" })).toBeNull();
    const privacy = await within(bar()).findByRole("button", { name: "Privacy" });
    expect(privacy).toHaveTextContent(/^Privacy$/);
    expect(privacy.querySelector("svg")).toBeNull();
    await user.click(privacy);
    const dialog = await screen.findByRole("dialog", { name: "Privacy" });
    expect(dialog).toHaveAttribute("data-privacy-dialog", "web");
    // the notice's own words, nothing more: no headings, no links
    expect(dialog).toHaveAccessibleDescription(noticeText(privacyNotice("web", true)));
    expect(within(dialog).queryAllByRole("heading", { level: 3 })).toHaveLength(0);
    expect(within(dialog).queryAllByRole("link")).toHaveLength(0);
    expect(h.deps.stored.get(seenKey("dialog"))).toBe("seen");
    // its × (named Close, as the Close at its foot on a phone's window is)
    const [x] = within(dialog).getAllByRole("button", { name: "Close" }).reverse();
    if (x === undefined) throw new Error("no Close");
    await user.click(x);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(within(bar()).getByRole("button", { name: "Privacy" }));
  });

  it("says only what the page can send: ngfxe's gateway at another address offers no counts, so none is named", async () => {
    const other: EnvFile = {
      ...hosted,
      internet: { relay: "https://relay.example.org/internet", wire: 1, cookie: "__Secure-ngfxe_code_dev" },
    };
    setPage(other, resolveFlags("", other, null));
    const h = await started();
    renderIn(h, <App />);
    // Home's notice: the phone's internet and the flash images, no counts
    const notice = await screen.findByRole("region", { name: "Privacy" });
    expect(notice).toHaveTextContent(
      "ngfxe runs entirely in this browser; a server is used only for the phone's internet and flash image downloads.",
    );
    const user = userEvent.setup();
    const bar = screen.getAllByRole("banner")[0];
    if (bar === undefined) throw new Error("no top bar");
    // the Settings menu offers no counts
    await user.click(within(bar).getByRole("button", { name: "Settings" }));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitemcheckbox", { name: /anonymous counts/i })).toBeNull();
    await user.keyboard("{Escape}");
    // and the dialog's whole words name none either
    await user.click(within(bar).getByRole("button", { name: "Privacy" }));
    const dialog = await screen.findByRole("dialog", { name: "Privacy" });
    expect(dialog).toHaveAttribute("data-privacy-dialog", "web");
    expect(dialog).toHaveAccessibleDescription(noticeText(privacyNotice("web", false)));
    expect(dialog.textContent).toMatch(/the phone's internet \(ngfxe's gateway\) and flash image downloads\./);
    expect(dialog.textContent).not.toMatch(/counts/);
  });

  it("opens from the phone view's top bar, whatever its width, and from the palette", async () => {
    const h = await started();
    renderIn(h, <App />);
    await act(async () => {
      await h.store.getState().powerOn(KEY);
    });
    await act(async () => {
      await running(h);
    });
    const user = userEvent.setup();
    const bar = screen.getByRole("banner");
    // Privacy in plain view; the website and the source, where the bar has no room, in the Help menu
    const privacy = within(bar).getByRole("button", { name: "Privacy" });
    expect(privacy.closest("[data-project-away]")).toBeNull();
    await user.click(privacy);
    const dialog = await screen.findByRole("dialog", { name: "Privacy" });
    // a page that names no gateway: nothing of one
    expect(dialog).toHaveAccessibleDescription(noticeText(privacyNotice("local", false)));
    expect(dialog.textContent).not.toMatch(/gateway/);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // opened with the mouse, it leaves the keyboard to the phone
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByRole("application"));
    });
    // the palette's Privacy
    act(() => {
      h.store.getState().setPalette(true);
    });
    await user.click(await screen.findByRole("option", { name: "Privacy" }));
    expect(await screen.findByRole("dialog", { name: "Privacy" })).toBeInTheDocument();
    expect(h.store.getState().dialog).toBe("privacy");
  });
});

describe("the desktop app's privacy", () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it("shows no notice on Home nor a card in the phone's view, and its top bar's Privacy says its own words", async () => {
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    expect(screen.queryByRole("region", { name: "Privacy" })).toBeNull();
    const user = userEvent.setup();
    const bar = screen.getByRole("banner");
    expect([...bar.querySelectorAll("[data-project-link]")].map((x) => x.getAttribute("data-project-link"))).toEqual([
      "guide",
      "privacy",
      "credits",
      "emulators",
    ]);
    await user.click(within(bar).getByRole("button", { name: "Privacy" }));
    const dialog = await screen.findByRole("dialog", { name: "Privacy" });
    expect(dialog).toHaveAttribute("data-privacy-dialog", "desktop");
    expect(dialog).toHaveAccessibleDescription(noticeText(privacyNotice("desktop", false)));
    expect(dialog).toHaveTextContent("the phone's internet uses your own connection");
    expect(dialog.textContent).not.toMatch(/gateway|browser/);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // a phone started straight away: no card in its view either
    await act(async () => {
      await h.store.getState().powerOn(KEY);
    });
    await act(async () => {
      await running(h);
    });
    await act(() => new Promise((ok) => setTimeout(ok, 50)));
    expect(card()).toBeNull();
    expect(within(screen.getByRole("banner")).getByRole("button", { name: "Privacy" })).toBeInTheDocument();
  });
});
