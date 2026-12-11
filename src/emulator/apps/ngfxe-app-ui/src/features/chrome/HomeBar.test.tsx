// SPDX-License-Identifier: MPL-2.0
// Home's bar on a page with a way back, over the demo core: the way back keeps its room on a phone-sized window; where
// the bar is short of room its parts give way in order (`./giveWay.ts`), the tools' words first, the links into the
// Settings menu, Guide last, never Skin editor, Privacy or the way back (the Settings menu has no Skin editor…: the
// bar's is in sight at every width, and the palette's opens it too); a phone-shaped window has no keyboard tools. The page test measures the bar by hand; the bars' scenes
// (`../../../test/skins-page-scenes.mjs`) and the shot matrix show it drawn. Under a finger its tools are 44 px each
// way.

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { EnvFile } from "@ngfxe/core";
import { App } from "../../app/App";
import { resolveFlags, setPage } from "../../core/flags";
import { renderIn, started } from "../../test/harness";
import { modelPage as demoModelPage } from "../../test/app";

/** The app at a model's page (its bar with a way back). */
async function modelPage() {
  const page = await demoModelPage();
  await screen.findByRole("button", { name: "Home" });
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

/** The bar measured by hand: `room` wide, its content `base` and what each part it still shows takes (`parts`, by a
 *  selector of the part), every other element of the page as wide as its room. */
function measured(room: number, base: number, parts: [string, number][]) {
  const bar = (el: HTMLElement) => el.hasAttribute("data-top-bar");
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) {
    return bar(this) ? room : 0;
  });
  vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockImplementation(function (this: HTMLElement) {
    if (!bar(this)) return 0;
    let content = base;
    for (const [part, takes] of parts) if (shown(this.querySelector(part))) content += takes;
    return Math.max(room, content);
  });
}

/** The bar's parts that give way, as a selector of each and what it takes (px), in their order. */
const PARTS: [string, number][] = [
  ["[data-bar-word]", 60],
  ["[data-project-away]", 70],
  ['[data-env-badge] [title^="Flags overridden"]', 30],
  ["[data-env-badge]", 50],
  ['[data-project-link="guide"]', 40],
];

afterEach(() => {
  vi.restoreAllMocks();
  setPage(null, resolveFlags("", null, null));
});

describe("Home's bar with a way back", () => {
  it("keeps the way back's room, and gives nothing way where the bar holds it all", async () => {
    await modelPage();
    const back = screen.getByRole("button", { name: "Home" });
    // the part beside the name: never narrower than the way back's own control
    const part = back.parentElement;
    expect(part?.className).toContain("min-w-control-sm");
    expect(part?.className).not.toContain("min-w-0");
    expect(back.className).toContain("shrink-0");
    // the tests' page lays nothing out: the bar's content no wider than its room, nothing gives way
    expect(document.querySelector("[data-top-bar]")).toHaveAttribute("data-give-way", "0");
    expect(shown(screen.getByRole("button", { name: "Skin editor" }))).toBe(true);
  });

  it("gives way where it has no room, in order: the tools' words, the links, Overrides, the environment's name, Guide, never the Skins tool", async () => {
    const local: EnvFile = { schema: "ngfxe.env/1", env: "local", public: false, overrides: "any" };
    setPage(local, resolveFlags("?flag.skins.editor=on", local, null));
    const skins = () => screen.queryByRole("button", { name: "Skin editor" });
    const site = () => document.querySelector("[data-project-away]");
    const over = () => screen.queryByTitle("Flags overridden (see Diagnostics)");
    const env = () => screen.queryByText("LOCAL");
    const guide = () => document.querySelector('[data-project-link="guide"]');
    const words = () => [...document.querySelectorAll("[data-top-bar] [data-bar-word]")].map(shown);
    // 460 px of content with every part: each room takes one more part away
    for (const [room, away] of [
      [460, 0],
      [440, 1],
      [380, 2],
      [320, 3],
      [280, 4],
      [230, 5],
      [100, 5],
    ] as const) {
      measured(room, 210, PARTS);
      const { unmount } = renderIn(await started(), <App />);
      await screen.findByRole("list", { name: "Phone instances" });
      await userEvent.setup().click(screen.getByRole("button", { name: "Demo Phone (AB-12)" }));
      await screen.findByRole("button", { name: "Home" });
      expect(document.querySelector("[data-top-bar]")).toHaveAttribute("data-give-way", String(away));
      // the words all go together: Skin editor's and every link's (their icons stay); while they show, the page's
      // title keeps its room (the crumb its whole width), so they give way before it does
      expect(words().every((w) => w === away < 1)).toBe(true);
      expect(document.querySelector("[data-bar-crumb]")).toHaveClass(away < 1 ? "shrink-0" : "shrink");
      expect([shown(site()), shown(over()), shown(env()), shown(guide()), shown(skins())]).toEqual([
        away < 2,
        away < 3,
        away < 4,
        away < 5,
        true,
      ]);
      // never the way back, nor Privacy
      expect(shown(screen.getByRole("button", { name: "Home" }))).toBe(true);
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
      "GitHub",
      "Try other emulators",
    ]);
    for (const w of named) expect(shown(w)).toBe(true);
  });

  it("keeps Skin editor in sight on a phone's bar at 360 and 390 px, the links giving way into the Settings menu first", async () => {
    // Home's bar under a finger, measured by hand: the wordmark, Skin editor, Privacy, Settings and the gaps 240 px;
    // the words 150, the source 88, Guide 44
    const phone: [string, number][] = [
      ["[data-bar-word]", 150],
      ["[data-project-away]", 88],
      ['[data-project-link="guide"]', 44],
    ];
    for (const [room, away, source] of [
      [360, 2, true],
      [390, 1, false],
    ] as const) {
      measured(room, 240, phone);
      const { unmount } = renderIn(await started(), <App />);
      await screen.findByRole("list", { name: "Phone instances" });
      expect(document.querySelector("[data-top-bar]")).toHaveAttribute("data-give-way", String(away));
      expect(shown(screen.getByRole("button", { name: "Skin editor" }))).toBe(true);
      expect(shown(screen.getByRole("button", { name: "Privacy" }))).toBe(true);
      // the source and *Try other emulators* away from the bar are in the Settings menu; Skin editor never is (the
      // bar's is in sight)
      await userEvent.setup().click(screen.getByRole("button", { name: "Settings" }));
      const menu = await screen.findByRole("menu");
      expect(within(menu).queryByRole("menuitem", { name: "Skin editor…" })).toBeNull();
      expect(within(menu).queryByRole("menuitem", { name: "GitHub" }) !== null).toBe(source);
      expect(within(menu).queryByRole("menuitem", { name: "Try other emulators" }) !== null).toBe(source);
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
