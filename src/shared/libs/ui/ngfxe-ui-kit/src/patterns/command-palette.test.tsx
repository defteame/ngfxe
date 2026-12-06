// SPDX-License-Identifier: MPL-2.0
// The command palette's close: while it closes it shows the list it had (an app places nothing once it is closed —
// the emulator's does —, and the list emptied under the search a person ran said "No matches." through the fade); the
// next opening starts afresh, its field empty. Its search: one list, the best match first; its rows a target tall,
// their shortcuts gone under a finger; on a phone a sheet under its handle with a Close.

import { cleanup, render, renderHook, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { Placed } from "../registry";
import { CommandPalette, paletteScore, useListThroughExit } from "./command-palette";

afterEach(cleanup);

const PLACED: readonly Placed[] = [
  {
    id: "files",
    menu: "phone",
    kind: "actions",
    joined: false,
    items: [
      { id: "screenshot", words: "Screenshot", run: () => undefined },
      { id: "snapshots", words: "Snapshots", run: () => undefined },
    ],
  },
] as unknown as readonly Placed[];
const NONE: readonly Placed[] = [];

describe("the command palette's close", () => {
  it("keeps the list it had while it closes, whatever is placed then; an opening shows what is placed", () => {
    const { result, rerender } = renderHook(({ placed, open }) => useListThroughExit(placed, open), {
      initialProps: { placed: PLACED, open: true },
    });
    expect(result.current).toBe(PLACED);
    // run, Escape, a click outside: closed, and the app placing nothing any more
    rerender({ placed: NONE, open: false });
    expect(result.current).toBe(PLACED);
    // opened again: what is placed now
    const next = [...PLACED];
    rerender({ placed: next, open: true });
    expect(result.current).toBe(next);
  });

  it("draws the rows it had, not its empty words, while closed with nothing placed; opened again, its field empty", async () => {
    const user = userEvent.setup();
    const props = { onOpenChange: () => undefined, headings: ["phone"] as const, onRun: () => undefined };
    const { rerender } = render(<CommandPalette {...props} open placed={PLACED} />);
    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByRole("combobox"), "Screen");
    expect(within(dialog).queryByRole("option", { name: "Screenshot" })).not.toBeNull();
    // the closing frame as the dialog draws it (its content kept while it fades): the same rows, no "No matches."
    rerender(<CommandPalette {...props} open={false} placed={NONE} />);
    const left = screen.queryByRole("dialog", { hidden: true });
    if (left) {
      expect(within(left).queryByText("No matches.")).toBeNull();
      expect(within(left).queryByRole("option", { name: "Screenshot", hidden: true })).not.toBeNull();
    }
    // opened again: a new search
    rerender(<CommandPalette {...props} open placed={PLACED} />);
    expect(within(screen.getByRole("dialog")).getByRole<HTMLInputElement>("combobox").value).toBe("");
  });
});

describe("the command palette's search", () => {
  const run = () => undefined;
  const SPEEDY: readonly Placed[] = [
    {
      id: "messages",
      menu: "phone",
      kind: "actions",
      joined: false,
      items: [
        { id: "mms", words: "Incoming multimedia message…", keywords: ["picture speed dial"], run },
        { id: "menu-status", words: "Menu: Status › Camera and microphone", run },
      ],
    },
    {
      id: "speed",
      menu: "emulator",
      kind: "choice",
      label: "Emulation speed",
      joined: false,
      items: [
        { id: "real", words: "Realtime", title: "Emulation speed: Realtime", on: true, shortcut: "Ctrl+1", run },
        { id: "fast", words: "Unlimited", title: "Emulation speed: Unlimited", run },
      ],
    },
  ] as unknown as readonly Placed[];

  it("scores a word's start over the words holding it, over a keyword or the heading holding it", () => {
    expect(paletteScore("speed", "Emulation speed: Realtime", ["emulator"])).toBeGreaterThan(
      paletteScore("speed", "Incoming multimedia message…", ["picture speed dial", "phone"]),
    );
    expect(paletteScore("eed", "Emulation speed: Realtime", [])).toBe(0.6);
    expect(paletteScore("phone", "Screenshot", ["phone"])).toBe(0.3);
    // letters scattered across words match nothing
    expect(paletteScore("spd", "Show developer options", ["view"])).toBe(0);
    // every word typed must match
    expect(paletteScore("speed real", "Emulation speed: Realtime", [])).toBe(1);
    expect(paletteScore("speed cake", "Emulation speed: Realtime", [])).toBe(0);
  });

  it("shows one list while a search is typed, the best match first, its headings gone", async () => {
    const user = userEvent.setup();
    render(<CommandPalette open placed={SPEEDY} headings={["phone", "emulator"]} onOpenChange={run} onRun={run} />);
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getAllByRole("group")).toHaveLength(2);
    await user.type(within(dialog).getByRole("combobox"), "speed");
    const options = within(dialog).getAllByRole("option");
    expect(options[0]?.textContent).toMatch(/^Emulation speed: Realtime/);
    expect(options.map((o) => o.textContent)).not.toContain("Menu: Status › Camera and microphone");
    expect(
      within(dialog)
        .queryAllByRole("presentation")
        .filter((e) => e.hasAttribute("cmdk-group-heading")),
    ).toEqual([]);
    expect(options[0]?.textContent).toBe("Emulation speed: RealtimeCtrl+1");
    expect(options[0]?.getAttribute("aria-current")).toBe("true");
  });

  it("gives every row a target's height and its shortcut a key's chip, gone under a finger", () => {
    render(<CommandPalette open placed={SPEEDY} headings={["phone", "emulator"]} onOpenChange={run} onRun={run} />);
    for (const item of document.querySelectorAll("[cmdk-item]")) {
      expect(item.getAttribute("class")?.split(/\s+/)).toContain("min-h-target");
    }
    const key = document.querySelector('[data-slot="command-shortcut"]');
    expect(key?.tagName).toBe("KBD");
    expect(key?.getAttribute("class")?.split(/\s+/)).toContain("pointer-coarse:hidden");
  });

  it("is a sheet on a phone under its handle, edge to edge, its field with a Close", () => {
    render(<CommandPalette open placed={SPEEDY} headings={["phone", "emulator"]} onOpenChange={run} onRun={run} />);
    const content = document.querySelector('[data-slot="dialog-content"]');
    expect(content?.getAttribute("data-layout")).toBe("sections");
    expect(content?.querySelector('[data-slot="sheet-handle"]')?.getAttribute("class")).toContain("phone:block");
    const close = within(screen.getByRole("dialog")).getByRole("button", { name: "Close" });
    expect(close.getAttribute("class")?.split(/\s+/)).toEqual(expect.arrayContaining(["hidden", "phone:inline-flex"]));
  });
});
