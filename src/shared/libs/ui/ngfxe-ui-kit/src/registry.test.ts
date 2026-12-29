// SPDX-License-Identifier: MPL-2.0
// The command service (`./registry.ts`): the scopes' registrations placed while each is active, anything run by its
// id from the context of that moment, the ids two things share found, and a press's binding.

import { describe, expect, it, vi } from "vitest";

import { boundTo, createCommandService, reasonOf, samePlaced, type Registration } from "./registry";

interface Ctx {
  running: boolean;
  fast: boolean;
  log: string[];
}

const ctx = (patch: Partial<Ctx> = {}): Ctx => ({ running: false, fast: false, log: [], ...patch });

const PAGE: Registration<Ctx, "palette" | "menu", "Page" | "Phone">[] = [
  {
    id: "home",
    menu: "Page",
    kind: "actions",
    at: ["palette"],
    items: (c) => [{ id: "home", words: "Home", run: () => c.log.push("home") }],
  },
];

const PHONE: Registration<Ctx, "palette" | "menu", "Page" | "Phone">[] = [
  {
    id: "speed",
    menu: "Phone",
    kind: "choice",
    label: "Speed",
    at: ["palette", "menu"],
    items: (c) => [
      {
        id: "slow",
        words: "Slow",
        on: !c.fast,
        disabled: !c.fast,
        run: () => c.log.push(`slow from ${String(c.fast)}`),
      },
      { id: "fast", words: "Fast", on: c.fast, run: () => c.log.push(`fast from ${String(c.fast)}`) },
    ],
  },
  {
    id: "pause",
    menu: "Phone",
    kind: "actions",
    at: ["menu"],
    items: (c) => [{ id: "pause", words: "Pause", run: () => c.log.push("pause item") }],
  },
];

const service = () =>
  createCommandService<Ctx, "palette" | "menu", "Page" | "Phone">([
    { id: "page", registrations: PAGE },
    {
      id: "phone",
      active: (c) => c.running,
      registrations: PHONE,
      commands: [{ id: "pause", can: (c) => !c.fast, run: (c) => c.log.push("pause command") }],
    },
  ]);

describe("the command service", () => {
  it("places the active scopes' registrations, in the scopes' order", () => {
    const s = service();
    expect(s.placed("palette", ctx()).map((g) => g.id)).toEqual(["home"]);
    expect(s.placed("palette", ctx({ running: true })).map((g) => g.id)).toEqual(["home", "speed"]);
    expect(s.placed("menu", ctx({ running: true })).map((g) => g.id)).toEqual(["speed", "pause"]);
  });

  it("runs a command by its id where it can, before an item of that id; none of an inactive scope", () => {
    const s = service();
    const c = ctx({ running: true });
    expect(s.execute("pause", c)).toBe(true);
    expect(c.log).toEqual(["pause command"]);
    const fast = ctx({ running: true, fast: true });
    expect(s.execute("pause", fast)).toBe(false);
    expect(fast.log).toEqual([]);
    const home = ctx();
    expect(s.execute("pause", home)).toBe(false);
    expect(s.execute("nothing", home)).toBe(false);
  });

  it("runs an item by its id as the context makes it then, an enabled one, in a placement where given", () => {
    const s = service();
    const fast = ctx({ running: true, fast: true });
    expect(s.execute("slow", fast)).toBe(true);
    expect(fast.log).toEqual(["slow from true"]);
    const slow = ctx({ running: true });
    expect(s.execute("slow", slow)).toBe(false);
    expect(s.execute("fast", slow, "menu")).toBe(true);
    expect(slow.log).toEqual(["fast from false"]);
    expect(s.execute("home", slow, "menu")).toBe(false);
    expect(s.execute("home", slow, "palette")).toBe(true);
  });

  it("finds the ids two commands, or two items of one placement, share", () => {
    expect(service().clashes(ctx({ running: true }), ["palette", "menu"])).toEqual([]);
    const s = createCommandService<Ctx, "palette" | "menu", "Page" | "Phone">([
      { id: "a", registrations: [...PAGE, ...PAGE], commands: [{ id: "x", run: vi.fn() }] },
      { id: "b", commands: [{ id: "x", run: vi.fn() }] },
    ]);
    expect(s.clashes(ctx(), ["palette", "menu"])).toEqual(["x", "home"]);
  });
});

describe("two placements the same", () => {
  it("are so where every field but what an item runs is, and not where one is not", () => {
    const s = service();
    const a = s.placed("menu", ctx({ running: true }));
    expect(samePlaced(a, s.placed("menu", ctx({ running: true })))).toBe(true);
    expect(samePlaced(a, s.placed("menu", ctx({ running: true, fast: true })))).toBe(false);
    expect(samePlaced(a, a.slice(1))).toBe(false);
    const [g] = a;
    const [item] = g?.items ?? [];
    if (g === undefined || item === undefined) throw new Error("no placement");
    const sub = (aside: string) => [{ ...g, sub: { title: "Speed", aside } }];
    expect(samePlaced(sub("Slow"), sub("Slow"))).toBe(true);
    expect(samePlaced(sub("Slow"), sub("Fast"))).toBe(false);
    const keyed = (k: string) => [{ ...g, items: [{ ...item, keywords: [k] }] }];
    expect(samePlaced(keyed("a"), keyed("a"))).toBe(true);
    expect(samePlaced(keyed("a"), keyed("b"))).toBe(false);
    expect(samePlaced(keyed("a"), [{ ...g, items: [{ ...item, keywords: ["a"], run: () => undefined }] }])).toBe(true);
  });
});

describe("a key's binding", () => {
  const BINDINGS = [
    { id: "palette", code: "KeyK", mod: true },
    { id: "help", code: "F1" },
  ];
  const press = (code: string, mod: Partial<Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
    code,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mod,
  });

  it("is the command of the key with the command key (Ctrl or ⌘) as bound, no other modifier", () => {
    expect(boundTo(press("KeyK", { ctrlKey: true }), BINDINGS)).toBe("palette");
    expect(boundTo(press("KeyK", { metaKey: true }), BINDINGS)).toBe("palette");
    expect(boundTo(press("KeyK"), BINDINGS)).toBeNull();
    expect(boundTo(press("KeyK", { ctrlKey: true, shiftKey: true }), BINDINGS)).toBeNull();
    expect(boundTo(press("F1"), BINDINGS)).toBe("help");
    expect(boundTo(press("F1", { ctrlKey: true }), BINDINGS)).toBeNull();
  });
});

describe("why a registration is grey", () => {
  const item = (disabled: boolean, hint?: string) => ({ disabled, hint });
  it("is what all of its items say, where none can act", () => {
    expect(reasonOf({ items: [item(true, "Open lid first"), item(true, "Open lid first")] })).toBe("Open lid first");
    expect(reasonOf({ items: [item(true, "Open lid first"), item(false, "Open lid first")] })).toBeUndefined();
    expect(reasonOf({ items: [item(true, "Open lid first"), item(true, "None sent yet")] })).toBeUndefined();
    expect(reasonOf({ items: [item(true)] })).toBeUndefined();
    expect(reasonOf({ items: [] })).toBeUndefined();
  });
});
