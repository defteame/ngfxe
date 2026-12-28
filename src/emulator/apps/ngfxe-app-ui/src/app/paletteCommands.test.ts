// SPDX-License-Identifier: MPL-2.0
// The page's own commands as the palette places them (`./paletteCommands.tsx`), and a registration added to the list
// placed with nothing else to edit.

import { UsersIcon } from "lucide-react";
import { describe, expect, it } from "vitest";

import { itemsFor, titleOf } from "@ngfxe/ui-kit/registry";
import { modelsOf } from "../model/library/models";
import { started } from "../test/harness";
import { APPEARANCE, HOME, type PageRegistration } from "./paletteCommands";

describe("the page's commands", () => {
  it("places Home's at Home as its page has them: each model's page, each phone to start, configured and its snapshots", async () => {
    const h = await started();
    const s = h.store.getState();
    const placed = itemsFor("palette", { s }, HOME);
    expect(placed.map((g) => g.menu)).toEqual(["Start new", "Start", "Phone instances", "Go to", "Help"]);
    const ids = placed.flatMap((g) => g.items.map((i) => i.id));
    // the first a useful one: a model's page; no All phones while there, which would go nowhere
    expect(ids[0]).toMatch(/^model-/);
    expect(ids).not.toContain("home");
    // no Refresh among the phone instances: the list stays current by itself
    expect(ids).not.toContain("refresh");
    expect(placed.find((g) => g.menu === "Go to")?.items.map((i) => i.id)).toEqual(["skins", "keymap"]);
    // Help: the quick guide and Credits and notices, which the bars' Guide and Credits open too
    const help = placed.at(-1)?.items ?? [];
    expect(help.map((i) => i.words)).toEqual(["Quick guide", "Credits and notices"]);
    help[0]?.run();
    expect(h.store.getState().dialog).toBe("guide");
    s.closeDialog();
    help[1]?.run();
    expect(h.store.getState().dialog).toBe("credits");
    s.closeDialog();
    // found by the README's word for it and either spelling of licence
    expect(help[1]?.keywords).toEqual(expect.arrayContaining(["acknowledgements", "licence", "license", "thanks"]));
    const phones = s.library?.phones ?? [];
    expect(phones.length).toBeGreaterThan(0);
    for (const p of phones) {
      expect(ids).toEqual(expect.arrayContaining([`start-${p.key}`, `configure-${p.key}`, `snapshots-${p.key}`]));
    }
    // on a page Home opened, the way back a command away
    s.openModel(modelsOf(s)[0]?.product ?? "AB-12");
    const goTo = itemsFor("palette", { s: h.store.getState() }, HOME).find((g) => g.menu === "Go to");
    expect(goTo?.items.map((i) => i.id)).toEqual(["home", "skins", "keymap"]);
    // by the way back's words, and found by its old one
    expect(goTo?.items[0]?.words).toBe("All phones");
    expect(goTo?.items[0]?.keywords).toContain("home");
    goTo?.items[0]?.run();
    expect(h.store.getState().route).toBe("home");
  });

  it("says the appearance's choices with their labels, the one in force marked, and runs the store's own", async () => {
    const h = await started();
    const placed = itemsFor("palette", { s: h.store.getState() }, APPEARANCE);
    const theme = placed.find((g) => g.id === "theme");
    expect(theme?.items.map((i) => (theme.kind === "choice" ? titleOf(theme, i) : i.words))).toEqual([
      "Theme: dark",
      "Theme: light",
      "Theme: system",
    ]);
    expect(theme?.items.filter((i) => i.on === true).map((i) => i.id)).toEqual([`theme-${h.store.getState().mode}`]);
    theme?.items.find((i) => i.id === "theme-light")?.run();
    expect(h.store.getState().mode).toBe("light");
    const page = placed.find((g) => g.id === "page");
    expect(page?.items.map((i) => i.id)).toEqual(["developer", "diagnostics", "privacy", "notices", "storage"]);
    // the notices said lately, whole, from anywhere
    page?.items.find((i) => i.id === "notices")?.run();
    expect(h.store.getState().dialog).toBe("notices");
    h.store.getState().closeDialog();
    // *Try other projects* under Help, from anywhere, found by the phones it is for too, and by its old words; it
    // opens its dialog
    const emulators = placed.find((g) => g.id === "emulators");
    expect(emulators?.menu).toBe("Help");
    expect(emulators?.items.map((i) => [i.id, i.words])).toEqual([["emulators", "Try other projects"]]);
    expect(emulators?.items[0]?.keywords).toEqual(expect.arrayContaining(["dct-3", "retro-phone", "other emulators"]));
    expect(emulators?.items[0]?.icon).toBe(UsersIcon);
    emulators?.items[0]?.run();
    expect(h.store.getState().dialog).toBe("emulators");
  });

  it("places a registration added to the list, with nothing else to edit", async () => {
    const h = await started();
    const added: PageRegistration = {
      id: "added",
      menu: "Appearance",
      kind: "actions",
      at: ["palette"],
      items: () => [{ id: "added", words: "A command added once", run: () => undefined }],
    };
    const placed = itemsFor("palette", { s: h.store.getState() }, [...APPEARANCE, added]);
    expect(placed.at(-1)?.items.map((i) => i.words)).toEqual(["A command added once"]);
  });
});
