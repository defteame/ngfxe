// SPDX-License-Identifier: MPL-2.0
// The app's command service (`./commands.ts`): its scopes, no id offered twice at once (`execute` could not tell them
// apart), every window command a phone command under its key map name, the palette's own command and key, and every
// heading the palette places under one it draws.

import { SHORTCUT_NAMES } from "@ngfxe/core";
import { afterEach, describe, expect, it } from "vitest";

import { boundTo } from "@ngfxe/ui-kit/registry";
import { PHONE_SCOPE, PLACEMENTS, type Ctx } from "../features/phone/registry/commands";
import { menuShown } from "../store/store";
import { type Harness, runningStore, started } from "../test/harness";
import { APP_COMMANDS, contextNow, PALETTE_HEADINGS } from "./commands";
import { PAGE_KEYS } from "./paletteCommands";

let h: Harness | null = null;

async function phone(): Promise<Harness> {
  const made = await runningStore("phone:everyday");
  h = made;
  return made;
}

afterEach(() => {
  h?.store.getState().stop(true);
  h = null;
});

const ctx = (s: Harness, more: Partial<Ctx> = {}): Ctx => ({
  s: s.store.getState(),
  immersive: false,
  narrow: false,
  links: { site: null },
  ...more,
});

describe("the app's command service", () => {
  it("places Home's at Home and the phone's while one runs, the page's own always", async () => {
    const home = await started();
    const at = (c: Ctx) => [...new Set(APP_COMMANDS.placed("palette", c).map((g) => g.menu))];
    expect(at(ctx(home))).toEqual(["Start new", "Start", "Phone instances", "Go to", "Help", "Appearance"]);
    const p = await phone();
    expect(at(ctx(p))).toEqual(["Phone", "Emulator", "View", "Help", "Appearance"]);
    // the quick guide under Help in both, once, and first under a running phone's; Credits and notices after it in
    // both, once (Home's own, a running phone's Help's); *Try other projects* after them in both, once (the page's own,
    // as the top bars' link)
    const help = (c: Ctx) => APP_COMMANDS.placed("palette", c).filter((g) => g.menu === "Help");
    expect(help(ctx(home)).flatMap((g) => g.items.map((i) => i.words))).toEqual([
      "Quick guide",
      "Credits and notices",
      "Try other projects",
    ]);
    expect(help(ctx(p))[0]?.items.map((i) => i.words)).toEqual(["Quick guide"]);
    for (const once of ["Quick guide", "Credits and notices", "Try other projects"])
      expect(
        help(ctx(p))
          .flatMap((g) => g.items.map((i) => i.words))
          .filter((w) => w === once),
      ).toHaveLength(1);
    expect(APP_COMMANDS.execute("guide", contextNow(p.store), "palette")).toBe(true);
    expect(p.store.getState().dialog).toBe("guide");
    p.store.getState().closeDialog();
    expect(APP_COMMANDS.execute("emulators", contextNow(p.store), "palette")).toBe(true);
    expect(p.store.getState().dialog).toBe("emulators");
  });

  it("offers no id twice at once, in any placement, at Home or while a phone runs, wide or narrow", async () => {
    const home = await started();
    expect(APP_COMMANDS.clashes(ctx(home), PLACEMENTS)).toEqual([]);
    const p = await phone();
    for (const narrow of [false, true])
      for (const immersive of [false, true])
        expect(APP_COMMANDS.clashes(ctx(p, { narrow, immersive }), PLACEMENTS)).toEqual([]);
  });

  it("has every window command under its key map name, run by its id as the store runs it", async () => {
    expect((PHONE_SCOPE.commands ?? []).map((c) => c.id).sort()).toEqual([...SHORTCUT_NAMES].sort());
    const p = await phone();
    expect(p.store.getState().phone?.status.paused).toBe(false);
    expect(APP_COMMANDS.execute("pause", contextNow(p.store))).toBe(true);
    expect(p.store.getState().phone?.status.paused).toBe(true);
    p.store.getState().runCommand("pause");
    expect(p.store.getState().phone?.status.paused).toBe(false);
    expect(APP_COMMANDS.execute("keymap", contextNow(p.store))).toBe(true);
    expect(menuShown(p.store.getState().menu)).toBe(true);
    expect(p.store.getState().menu.section).toBe("keyboard");
  });

  it("runs none of the phone's while no phone runs (an item of Home's by the same id is Home's own)", async () => {
    const home = await started();
    const c = contextNow(home.store);
    expect(PHONE_SCOPE.active?.(c)).toBe(false);
    const homes = new Set(APP_COMMANDS.placed("palette", c).flatMap((g) => g.items.map((i) => i.id)));
    expect([...homes].filter((id) => (SHORTCUT_NAMES as readonly string[]).includes(id))).toEqual(["keymap"]);
    for (const name of SHORTCUT_NAMES.filter((n) => !homes.has(n))) expect(APP_COMMANDS.execute(name, c)).toBe(false);
  });

  it("opens and closes the palette by its own key, never while a dialog is open", async () => {
    const home = await started();
    const id = boundTo({ code: "KeyK", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }, PAGE_KEYS);
    expect(id).toBe("palette");
    expect(APP_COMMANDS.execute("palette", contextNow(home.store))).toBe(true);
    expect(home.store.getState().palette).toBe(true);
    expect(APP_COMMANDS.execute("palette", contextNow(home.store))).toBe(true);
    expect(home.store.getState().palette).toBe(false);
    home.store.getState().openDialog("privacy");
    expect(APP_COMMANDS.execute("palette", contextNow(home.store))).toBe(false);
    expect(home.store.getState().palette).toBe(false);
  });

  it("draws every heading it places under", async () => {
    const home = await started();
    const p = await phone();
    for (const c of [ctx(home), ctx(p)])
      for (const g of APP_COMMANDS.placed("palette", c)) expect(PALETTE_HEADINGS).toContain(g.menu);
  });
});
