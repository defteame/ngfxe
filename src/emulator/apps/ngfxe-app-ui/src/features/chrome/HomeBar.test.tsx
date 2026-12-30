// SPDX-License-Identifier: MPL-2.0
// Home's bar on a page with a way back, over the demo core: the way back keeps its room on a phone-sized window; where
// the bar is short of room its parts give way in order (`./giveWay.ts`), Skin editor's word first, then the links, each
// whole (a link is its words alone), into the Settings menu, Guide last, never Skin editor, Privacy or the way back
// (the Settings menu has no Skin editor…: the bar's is in sight at every width, and the palette's opens it too); a
// phone-shaped window has no keyboard tools. The page test measures the bar by hand; the bars' scenes
// (`../../../test/skins-page-scenes.mjs`) and the shot matrix show it drawn. Under a finger its tools are 44 px each
// way.

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ANDROID_DOWNLOAD } from "@ngfxe/brand/project";
import { FAMILIES, type EnvFile } from "@ngfxe/core";
import { App } from "../../app/App";
import { resolveFlags, setPage } from "../../core/flags";
import { ANDROID_WORDS } from "../../model/pwa/offer";
import { installStore } from "../../store/install";
import { renderIn, started } from "../../test/harness";
import { modelPage as demoModelPage } from "../../test/app";

/** The app at a model's page (its bar with a way back). */
async function modelPage() {
  const page = await demoModelPage();
  await screen.findByRole("button", { name: "All phones" });
  return page;
}

/** `el`, which the page must have. */
function must<T extends Element>(el: T | null | undefined): T {
  if (!el) throw new Error("not on the page");
  return el;
}

/** Whether `el` is drawn: neither it nor what holds it hidden. */
function shown(el: Element | null): boolean {
  for (let at = el; at !== null; at = at.parentElement) if (at.classList.contains("hidden")) return false;
  return el !== null;
}

/** The bar measured by hand: `room` wide, its last item ending where `base` and what each part it still shows takes
 *  (`parts`, by a selector of the part) end, every other element of the page nowhere. */
function measured(room: number, base: number, parts: [string, number][]) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.hasAttribute("data-top-bar")) return new DOMRect(0, 0, room, 48);
    const bar = this.parentElement;
    if (bar?.hasAttribute("data-top-bar") !== true || this !== bar.lastElementChild) return new DOMRect();
    let content = base;
    for (const [part, takes] of parts) if (shown(bar.querySelector(part))) content += takes;
    return new DOMRect(0, 0, content, 32);
  });
}

/** The bar's parts that give way, as a selector of each and what it takes (px), in their order (the website is
 *  none of a page whose environment names no site). */
const PARTS: [string, number][] = [
  ['[data-give-way-part="skins"] [data-bar-word]', 50],
  ['[data-project-link="emulators"]', 60],
  ['[data-project-link="source"]', 40],
  ['[data-project-link="site"]', 50],
  ['[data-env-badge] [title^="Flags overridden"]', 30],
  ["[data-env-badge]", 50],
  ['[data-project-link="credits"]', 30],
  ['[data-project-link="guide"]', 30],
];

afterEach(() => {
  vi.restoreAllMocks();
  setPage(null, resolveFlags("", null, null));
});

describe("Home's bar with a way back", () => {
  it("has the Android app's download in its Settings menu on Android, not for a model it doesn't run", async () => {
    installStore.setState({ android: "chromium" });
    try {
      const { h } = await modelPage();
      const user = userEvent.setup();
      const opened = async () => {
        await user.click(screen.getByRole("button", { name: "Settings" }));
        const menu = await screen.findByRole("menu");
        const row = within(menu).queryByRole("menuitem", { name: ANDROID_WORDS });
        return row;
      };
      const open = vi.spyOn(window, "open").mockReturnValue(null);
      const row = await opened();
      expect(row).not.toBeNull();
      await user.click(must(row));
      expect(open).toHaveBeenCalledWith(ANDROID_DOWNLOAD, "_blank", "noopener,noreferrer");
      act(() => {
        const { flow } = h.store.getState();
        h.store.setState({ flow: { ...flow, product: FAMILIES[0]?.table.models[0]?.product ?? "" } });
      });
      expect(await opened()).toBeNull();
    } finally {
      installStore.setState({ android: null });
    }
  });

  it("keeps the way back's room, and gives nothing way where the bar holds it all", async () => {
    await modelPage();
    const back = screen.getByRole("button", { name: "All phones" });
    // the part beside the name: never narrower than the way back, its word whole
    const part = back.parentElement;
    expect(part).toHaveClass("min-w-min", "grid-cols-[max-content_minmax(0,1fr)]");
    expect(part?.className).not.toContain("min-w-0");
    expect(back.className).toContain("shrink-0");
    // the tests' page lays nothing out: the bar's content no wider than its room, nothing gives way
    expect(document.querySelector("[data-top-bar]")).toHaveAttribute("data-give-way", "0");
    expect(shown(screen.getByRole("button", { name: "Skin editor" }))).toBe(true);
    // what runs past its end as it gives way never gives the page scrollbars, which would take of its room
    expect(document.querySelector("[data-top-bar]")?.parentElement).toHaveClass("overflow-x-clip");
  });

  it("gives way where it has no room, in order: Skin editor's word, the links out, Overrides, the environment's name with the title's room, Credits, Guide, never the Skins tool", async () => {
    const local: EnvFile = { schema: "ngfxe.env/1", env: "local", public: false, overrides: "any" };
    setPage(local, resolveFlags("?flag.skins.editor=on", local, null));
    const skins = () => screen.queryByRole("button", { name: "Skin editor" });
    const link = (l: string) => () => document.querySelector(`[data-project-link="${l}"]`);
    const over = () => screen.queryByTitle("Flags overridden (see Diagnostics)");
    const env = () => screen.queryByText("LOCAL");
    const word = () => document.querySelector('[data-give-way-part="skins"] [data-bar-word]');
    // 500 px of content with every part (no website: the environment names none): each room takes parts away, one
    // level at a time, as far as it must
    for (const [room, away] of [
      [500, 0],
      [460, 1],
      [400, 2],
      [360, 3],
      [340, 5],
      [300, 6],
      [260, 7],
      [220, 8],
      [100, 8],
    ] as const) {
      measured(room, 210, PARTS);
      const { unmount } = renderIn(await started(), <App />);
      await screen.findByRole("list", { name: "Phone instances" });
      await userEvent.setup().click(screen.getByRole("button", { name: "Demo Phone (AB-12)" }));
      await screen.findByRole("button", { name: "All phones" });
      expect(document.querySelector("[data-top-bar]")).toHaveAttribute("data-give-way", String(away));
      // Skin editor's word first (its icon stays); the links each whole, never their words alone; while Skin editor's
      // word, the links out and Overrides show, the page's title keeps its room (the crumb its whole width), so they
      // give way before it does
      expect(shown(word())).toBe(away < 1);
      expect(document.querySelector("[data-bar-crumb]")).toHaveClass(away < 6 ? "shrink-0" : "shrink");
      expect([
        shown(link("emulators")()),
        shown(link("source")()),
        shown(over()),
        shown(env()),
        shown(link("credits")()),
        shown(link("guide")()),
        shown(skins()),
      ]).toEqual([away < 2, away < 3, away < 5, away < 6, away < 7, away < 8, true]);
      for (const l of document.querySelectorAll("[data-project-link] [data-bar-word]")) expect(shown(l)).toBe(true);
      // never the way back, nor Privacy
      expect(shown(screen.getByRole("button", { name: "All phones" }))).toBe(true);
      expect(shown(screen.getByRole("button", { name: "Privacy" }))).toBe(true);
      unmount();
      vi.restoreAllMocks();
    }
  });

  it("gives the page's title its room: the palette's field its sign alone under 1024 px, the title whole or away", async () => {
    await modelPage();
    const title = document.querySelector("[data-top-bar] [data-bar-title]");
    if (!(title instanceof HTMLElement)) throw new Error("no title in the bar");
    expect(title.textContent).toBe("Demo Phone");
    // never cut short to an ellipsis: whole, or away while the bar has no room for it
    expect(title.className).not.toContain("truncate");
    expect(title).toHaveAttribute("data-bar-title", "whole");
    // the palette's hint a field from 1024 px where the bar holds a title (from 768 px on Home's own)
    const hint = document.querySelector("[data-top-bar] [data-palette-hint]");
    expect(hint?.className).toContain("@5xl/page:w-56");
    expect(hint?.className).not.toContain("@3xl/page:w-56");
  });

  it("stands the links beside the tools: after Skin editor, a rule either side, before the palette's hint", async () => {
    await modelPage();
    const bar = must(document.querySelector<HTMLElement>("[data-top-bar]"));
    const links = must(bar.querySelector<HTMLElement>("[data-project-links]"));
    const skins = screen.getByRole("button", { name: "Skin editor" });
    const hint = must(bar.querySelector<HTMLElement>("[data-palette-hint]"));
    expect(skins.compareDocumentPosition(links)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(links.compareDocumentPosition(hint)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    // in the tools' group at the bar's end, not beside the way back
    expect(links.parentElement).toBe(skins.closest("[data-give-way-part]")?.parentElement);
    const rules = [...links.querySelectorAll(':scope > [data-slot="separator"]')];
    expect(rules.map((r) => r.classList.contains("hidden"))).toEqual([false, false]);
    // on a phone-sized window the rule after them goes, so the tools keep their room
    expect(rules[1]).toHaveClass("@max-[30rem]/page:hidden");
  });

  it("names its tools where it has room: Skin editor's word and every link's, a finger raising no tooltip", async () => {
    await modelPage();
    const named = [...document.querySelectorAll<HTMLElement>("[data-top-bar] [data-bar-word]")];
    expect(named.map((w) => w.textContent)).toEqual([
      "Skin editor",
      "Guide",
      "Privacy",
      "Credits",
      "GitHub",
      "Try other projects",
    ]);
    for (const w of named) expect(shown(w)).toBe(true);
    // the links carry no sign: Skin editor's tool keeps its own
    expect(document.querySelector("[data-project-links] svg")).toBeNull();
    expect(screen.getByRole("button", { name: "Skin editor" }).querySelector("svg")).not.toBeNull();
  });

  it("keeps Skin editor in sight on a phone's bar at 330 and 390 px, the links giving way whole into the Settings menu first", async () => {
    // Home's bar under a finger, measured by hand: the wordmark, Skin editor, Privacy, Settings and the gaps 240 px;
    // Skin editor's word 80, *Try other projects* 120, the source 55, Credits 55, Guide 45 (no website: no site named)
    const phone: [string, number][] = [
      ['[data-give-way-part="skins"] [data-bar-word]', 80],
      ['[data-project-link="emulators"]', 120],
      ['[data-project-link="source"]', 55],
      ['[data-project-link="credits"]', 55],
      ['[data-project-link="guide"]', 45],
    ];
    for (const [room, away, credits] of [
      [390, 3, false],
      [330, 7, true],
    ] as const) {
      measured(room, 240, phone);
      const { unmount } = renderIn(await started(), <App />);
      await screen.findByRole("list", { name: "Phone instances" });
      expect(document.querySelector("[data-top-bar]")).toHaveAttribute("data-give-way", String(away));
      expect(shown(screen.getByRole("button", { name: "Skin editor" }))).toBe(true);
      expect(shown(screen.getByRole("button", { name: "Privacy" }))).toBe(true);
      expect(shown(document.querySelector('[data-project-link="guide"]'))).toBe(true);
      // each link away from the bar is in the Settings menu, its words alone, in the bar's order; Skin editor never is
      // (the bar's is in sight)
      await userEvent.setup().click(screen.getByRole("button", { name: "Settings" }));
      const menu = await screen.findByRole("menu");
      expect(within(menu).queryByRole("menuitem", { name: "Skin editor…" })).toBeNull();
      const inMenu = ["Credits and notices", "GitHub", "Try other projects"].filter(
        (name) => within(menu).queryByRole("menuitem", { name }) !== null,
      );
      expect(inMenu).toEqual(
        credits ? ["Credits and notices", "GitHub", "Try other projects"] : ["GitHub", "Try other projects"],
      );
      for (const name of inMenu) expect(within(menu).getByRole("menuitem", { name }).querySelector("svg")).toBeNull();
      unmount();
      vi.restoreAllMocks();
    }
  });

  it("keeps the Skins tool on Home's own bar, which has no way back", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    expect(document.querySelector("[data-top-bar] [data-palette-hint]")?.className).toContain("@3xl/page:w-56");
    expect(shown(screen.getByRole("button", { name: "Skin editor" }))).toBe(true);
  });

  it("has no Skin editor… in its Settings menu: the bar's Skin editor is its door, and the palette's opens it too", async () => {
    const { h, user } = await modelPage();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitem", { name: "Skin editor…" })).toBeNull();
    await user.keyboard("{Escape}");
    await user.keyboard("{Control>}k{/Control}");
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    await user.type(within(palette).getByRole("combobox"), "skin editor");
    await user.click(within(palette).getByRole("option", { name: /Skin editor/ }));
    await screen.findByRole("heading", { level: 2, name: "Skin editor" });
    expect(h.store.getState().route).toBe("skins");
  });
});

describe("Home's bar under a finger", () => {
  it("draws the skin library's, the keyboard map's and Settings' buttons 44 px each way, a mouse's as they are", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    const tools = () =>
      ["Skin editor", "Edit keyboard map…", "Settings"].map((name) => screen.getByRole("button", { name }).className);
    for (const c of tools()) expect(c).not.toContain("min-h-target");
    // a finger's tap anywhere on the page: the person works it by touch
    act(() => {
      window.dispatchEvent(new Event("touchend"));
    });
    for (const c of tools()) expect(c.split(" ")).toEqual(expect.arrayContaining(["min-h-target", "min-w-target"]));
  });

  it("has no keyboard tools on a phone turned on its side, where there is no keyboard to map", async () => {
    // a phone turned on its side: a finger alone, a window too short for a tablet's
    const real = window.matchMedia.bind(window);
    vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
      const list = real(q);
      const answers: Record<string, boolean> = {
        "(hover: hover)": false,
        "(max-width: 639.98px), (max-height: 499.98px) and (pointer: coarse)": true,
      };
      const answer = answers[q];
      Object.defineProperty(list, "matches", { get: () => answer ?? real(q).matches });
      return list;
    });
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    expect(shown(screen.getByRole("button", { name: "Edit keyboard map…" }))).toBe(false);
    expect(shown(document.querySelector("[data-top-bar] [data-palette-hint]"))).toBe(false);
    // the links keep their words where the bar has room
    expect(shown(screen.getByRole("button", { name: "Privacy" }).querySelector("[data-bar-word]"))).toBe(true);
  });
});
