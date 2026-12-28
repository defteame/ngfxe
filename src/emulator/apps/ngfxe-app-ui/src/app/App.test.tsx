// SPDX-License-Identifier: MPL-2.0
// The page around the views: the core the query asks for, a core that cannot start said plainly, the theme on the
// document, files dropped anywhere imported (folders walked), the test drivers' read-only view, and leaving the page or
// closing the desktop's window, held only while a skin draft is still to be kept.

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { StartFailure } from "./StartFailure";
import { coreKindOf, createCore } from "../core";
import { resolveFlags, setPage } from "../core/flags";
import { createMockCore } from "../core/mock";
import type { Core, CoreEventName, ImageTransfer } from "../core/types";
import type { DragGuess } from "../model/input/dropRoute";
import { loadSkinEditor } from "../features/skin-editor";
import { installTestHooks, testState } from "./page";
import { advance, freeze, onTestsClock, person, runningOn, settle, settled } from "../test/clock";
import { renderIn, started } from "../test/harness";

// a phone's run, a draft's keep and a stop's files on the tests' clock (`../test/clock.ts`), never the host's speed
onTestsClock();

/** The skin editor (its flag on) on one of the person's own packages, the demo's built-in one duplicated, and key 5
 *  moved to `x`. */
async function changedInEditor(x: number) {
  const user = person();
  await user.click(await screen.findByRole("button", { name: "Skin editor" }));
  await user.click(
    within(await screen.findByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Duplicate…" }),
  );
  await user.click(
    within(await screen.findByRole("dialog", { name: "Duplicate skin" })).getByRole("button", { name: "Duplicate" }),
  );
  await user.click(
    within(await screen.findByRole("article", { name: "Demo Phone copy" })).getByRole("button", { name: "Edit" }),
  );
  await screen.findByRole("button", { name: "All checks pass" });
  // mirror mode off: key 5, on the keypad's axis, is its own mirror image, and in mirror mode only slides along it
  const mirror = screen.getByRole("button", { name: "Mirror" });
  if (mirror.getAttribute("aria-pressed") === "true") await user.click(mirror);
  await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
  await user.clear(screen.getByLabelText("x"));
  await user.type(screen.getByLabelText("x"), String(x));
  await user.tab();
  return user;
}

/** Whether leaving the page now asks first (`beforeunload` held). */
function leaveAsks(): boolean {
  const e = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(e);
  return e.defaultPrevented;
}

describe("the page", () => {
  it("runs the machine's core unless the address asks for @ngfxe/core's mock or the demo", async () => {
    expect(coreKindOf("")).toBe("wasm");
    expect(coreKindOf("?core=mock")).toBe("mock");
    expect(coreKindOf("?core=demo&power=x")).toBe("demo");
    expect(coreKindOf("?core=other")).toBe("wasm");
    for (const kind of ["mock", "demo"] as const) {
      const core = await createCore(kind);
      expect((await core.ready()).kind).toBe(kind);
      core.dispose();
    }
  });

  it("says plainly when the core cannot start, and offers the demo", () => {
    render(<StartFailure message="no WebAssembly here" />);
    expect(screen.getByRole("alert")).toHaveTextContent("The emulator could not start");
    expect(screen.getByRole("alert")).toHaveTextContent("no WebAssembly here");
    expect(screen.getByRole("link", { name: "Open the demo" })).toHaveAttribute("href", "?core=demo");
  });

  it("puts the mode and the hue on the document: dark, and the theme's own hue, unless chosen otherwise", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    expect(document.documentElement.dataset.mode).toBe("dark");
    // no hue chosen: the theme's own (its `--hue-default`), no attribute
    expect(document.documentElement.dataset.hue).toBeUndefined();
    act(() => {
      h.store.getState().setMode("light");
    });
    expect(document.documentElement.dataset.mode).toBe("light");
    const user = person();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(await screen.findByRole("menuitemradio", { name: "System" }));
    expect(document.documentElement.dataset.mode).toBe("system");
    expect(h.deps.stored.get("ngfxe.mode")).toBe("system");
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(await screen.findByRole("menuitemradio", { name: "Violet" }));
    expect(document.documentElement.dataset.hue).toBe("violet");
    expect(h.deps.stored.get("ngfxe.hue")).toBe("violet");
  });

  it("puts the phone's stage on the document, chosen from the settings menu: Minimal or Screen light with no phone", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    // Minimal unless chosen otherwise
    expect(document.documentElement.dataset.stage).toBe("minimal");
    const user = person();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const radios = await screen.findAllByRole("menuitemradio");
    const stages = radios.filter((r) =>
      /^(Minimal|Screen light|Phone lights|Studio|Aurora)/.test(r.textContent.trim()),
    );
    // with no phone the two that need no lights of a phone's own
    expect(stages.map((r) => r.textContent.trim())).toEqual(["Minimal", "Screen light"]);
    expect(stages[0]).toHaveAttribute("aria-checked", "true");
    await user.click(await screen.findByRole("menuitemradio", { name: "Screen light" }));
    expect(document.documentElement.dataset.stage).toBe("dynamic");
    expect(h.deps.stored.get("ngfxe.stage")).toBe("dynamic");
  });

  it("takes in files dropped anywhere on it", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    const f = new File(["x"], "dropped.nor");
    const dataTransfer = {
      types: ["Files"],
      items: [{ kind: "file", webkitGetAsEntry: () => null }],
      files: [f],
      dropEffect: "none",
    };
    fireEvent.dragEnter(window, { dataTransfer });
    expect(await screen.findByText("Drop to add them")).toBeInTheDocument();
    fireEvent.drop(window, { dataTransfer });
    await waitFor(() => {
      expect(h.store.getState().library?.images.some((i) => i.key === "images/dropped.nor")).toBe(true);
    });
    expect(screen.queryByText("Drop to add them")).toBeNull();
    expect(screen.getByText("1 flash image imported")).toBeInTheDocument();
  });

  it("shows the drop overlay while the host says files are dragged over its window", async () => {
    // the desktop's shell takes drops itself (the page sees no drag event): its core says what a drag holds
    const core = createMockCore({ tickMs: 20 });
    const drags = new Set<(guess: DragGuess | null) => void>();
    const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
    core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
      if (event !== "drag") return on(event, cb);
      const f = cb as (guess: DragGuess | null) => void;
      drags.add(f);
      return () => drags.delete(f);
    }) as Core["on"];
    const h = await started({ tickMs: 20 }, core);
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    const say = (guess: DragGuess | null) => {
      act(() => {
        for (const f of drags) f(guess);
      });
    };
    say("content");
    expect(await screen.findByText("The demo installs nothing")).toBeInTheDocument();
    say(null);
    expect(screen.queryByText("The demo installs nothing")).toBeNull();
    say("unknown");
    expect(document.querySelector("[data-drop-overlay]")).not.toBeNull();
    say(null);
    expect(document.querySelector("[data-drop-overlay]")).toBeNull();
  });

  it("asks as Stop asks when the host's window is asked to close while a phone runs", async () => {
    // the desktop's shell holds its close while a phone runs and its core says so (`closeAsked`): the window closes
    // once the person has stopped the phone, at once with none running, never after a Cancel
    const core = createMockCore({ tickMs: 20 });
    const asks = new Set<() => void>();
    const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
    core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
      if (event !== "closeAsked") return on(event, cb);
      const f = cb as () => void;
      asks.add(f);
      return () => asks.delete(f);
    }) as Core["on"];
    let closes = 0;
    core.closeWindow = () => {
      closes++;
    };
    const h = await started({ tickMs: 20 }, core);
    renderIn(h, <App />);
    freeze();
    await screen.findByRole("list", { name: "Start new" });
    const ask = () => {
      act(() => {
        for (const f of asks) f();
      });
    };
    ask();
    await waitFor(() => {
      expect(closes).toBe(1);
    });
    await settled(() => h.store.getState().powerOn());
    await runningOn(h);
    const user = person();
    ask();
    const dialog = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().phone?.state).toBe("running");
    expect(h.store.getState().closeAsked).toBe(false);
    expect(closes).toBe(1);
    ask();
    const again = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    await user.click(within(again).getByRole("button", { name: "Stop now" }));
    await waitFor(() => {
      expect(closes).toBe(2);
    });
    expect(h.store.getState().phone).toBeNull();
  });

  describe("with a skin draft to keep", () => {
    afterEach(() => {
      setPage(null, resolveFlags("", null, null));
    });

    it("asks before the page is left only while a skin draft's keep is pending", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      // the editor's chunk loaded on the host's time, the page then on the tests' clock from its first render
      await loadSkinEditor();
      const h = await started();
      renderIn(h, <App />);
      freeze();
      await screen.findByRole("list", { name: "Phone instances" });
      expect(leaveAsks()).toBe(false);
      const kept = vi.spyOn(h.core, "skinKeepDraft");
      await changedInEditor(130);
      // the change waits its second: leaving asks, and keeps it at once
      expect(leaveAsks()).toBe(true);
      await waitFor(() => {
        expect(kept).toHaveBeenCalledTimes(1);
      });
      // kept: leaving asks nothing
      await waitFor(() => {
        expect(leaveAsks()).toBe(false);
      });
    });

    it("holds the desktop's close while a skin draft's keep is pending, and closes the window once it is kept", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const core = createMockCore({ tickMs: 20 });
      const ready = core.ready.bind(core);
      core.ready = async () => {
        const r = await ready();
        return { ...r, capabilities: [...r.capabilities, "host_files"] as typeof r.capabilities };
      };
      const asks = new Set<() => void>();
      const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
      core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
        if (event !== "closeAsked") return on(event, cb);
        const f = cb as () => void;
        asks.add(f);
        return () => asks.delete(f);
      }) as Core["on"];
      const holds: boolean[] = [];
      core.holdClose = (hold) => {
        holds.push(hold);
      };
      let closes = 0;
      core.closeWindow = () => {
        closes++;
      };
      // the keep answered only when the test lets it
      let keep: () => void = () => undefined;
      const keepDraft = core.skinKeepDraft.bind(core);
      core.skinKeepDraft = (id, draft) =>
        new Promise((ok, no) => {
          keep = () => {
            keepDraft(id, draft).then(ok, no);
          };
        });
      await loadSkinEditor();
      const h = await started({ tickMs: 20 }, core);
      renderIn(h, <App />);
      freeze();
      await screen.findByRole("list", { name: "Start new" });
      await changedInEditor(130);
      // a keep pending: the desktop's close held, and asked of the page
      await waitFor(() => {
        expect(holds.at(-1)).toBe(true);
      });
      act(() => {
        for (const f of asks) f();
      });
      await advance(50);
      expect(closes).toBe(0);
      // kept: the window closes, the hold let go
      act(() => {
        keep();
      });
      await waitFor(() => {
        expect(closes).toBe(1);
      });
      expect(holds.at(-1)).toBe(false);
    });
  });

  it("closes the window only once a phone stopped to be deleted is deleted", async () => {
    const core = createMockCore({ tickMs: 20 });
    const asks = new Set<() => void>();
    const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
    core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
      if (event !== "closeAsked") return on(event, cb);
      const f = cb as () => void;
      asks.add(f);
      return () => asks.delete(f);
    }) as Core["on"];
    let closes = 0;
    core.closeWindow = () => {
      closes++;
    };
    const h = await started({ tickMs: 20 }, core);
    renderIn(h, <App />);
    freeze();
    await screen.findByRole("list", { name: "Start new" });
    await settled(() => h.store.getState().startPhone("phone:everyday"));
    await runningOn(h);
    act(() => {
      for (const f of asks) f();
    });
    await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    let done: Promise<void> = Promise.resolve();
    act(() => {
      done = h.store.getState().stopAndDelete();
    });
    // stopped, and still to delete: the window stays
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().removing).toBe("phone:everyday");
    expect(closes).toBe(0);
    await settle(done);
    expect(h.store.getState().removing).toBeNull();
    expect(h.store.getState().library?.phones.some((p) => p.key === "phone:everyday")).toBe(false);
    await waitFor(() => {
      expect(closes).toBe(1);
    });
  });

  it("gives the test drivers a read-only view of itself, the core's probe where it runs a machine, and a phone made", async () => {
    const h = await started();
    installTestHooks(h.store, h.core);
    const hooks = (
      window as unknown as {
        __ngfxe: {
          version: number;
          state: () => unknown;
          probe: (r: unknown, image: Blob) => Promise<unknown>;
          hash: (path: string) => Promise<unknown>;
          runFor: (ms: number) => void;
          make: (image: string, name?: string) => Promise<string | null>;
        };
      }
    ).__ngfxe;
    expect(hooks.version).toBe(6);
    expect(typeof hooks.runFor).toBe("function");
    // a scene's setup: a phone made of a firmware image, not started
    const key = await hooks.make("dies/ab12-0100/r3/final.nor", "Setup phone");
    expect(key).toBe("phone:setup-phone");
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().library?.phones.some((p) => p.key === key && p.name === "Setup phone")).toBe(true);
    await expect(hooks.probe({ steps: 1 }, new Blob([]))).rejects.toThrow(/no probe/);
    await expect(hooks.hash("phones/x/media/a.nor")).rejects.toThrow(/no probe/);
    expect(hooks.state()).toMatchObject({ phase: "ready", phone: { open: false }, model: { scanning: false } });
    freeze();
    await settled(() => h.store.getState().powerOn());
    await runningOn(h);
    const s = testState(h.store.getState(), h.core) as {
      phone: { state: string; names: string[]; keys_down: number[] };
    };
    expect(s.phone.state).toBe("running");
    expect(s.phone.names).toContain("*");
    expect(s.phone.keys_down).toEqual([]);
  });

  it("tells the test drivers which phones and images have a memory card's slot, and the card in it", async () => {
    type Slots = {
      phones: { key: string; card_slot: { card?: number } | null }[];
      firmwareImages: { key: string; card_slot: boolean | null }[];
    };
    const image = "dies/ab12-0100/r3/final.nor";
    const h = await started({ card: "none" });
    const key = await h.store.getState().makeNew(image, false, "With a card");
    const s = testState(h.store.getState(), h.core) as Slots;
    expect(s.firmwareImages.find((i) => i.key === image)?.card_slot).toBe(true);
    expect(s.phones.find((p) => p.key === key)?.card_slot?.card).toBeGreaterThan(0);
    // an image the core has no description of: not known; a board without a slot, and its phone: none
    const lib = h.store.getState().library;
    if (lib === null) throw new Error("no library");
    const unread = { ...lib, panels: lib.panels.map(([k, p]) => [k, { ...p, face: null }] as [string, typeof p]) };
    const of = (library: typeof lib) => testState({ ...h.store.getState(), library }, h.core) as Slots;
    expect(of(unread).firmwareImages.find((i) => i.key === image)?.card_slot).toBeNull();
    const plain = await started();
    const none = testState(plain.store.getState(), plain.core) as Slots;
    expect(none.firmwareImages.find((i) => i.key === image)?.card_slot).toBe(false);
    expect(none.phones.every((p) => p.card_slot === null)).toBe(true);
  });

  it("lets the test drivers alone give the next context an output latency hint: a positive number of seconds, else none", async () => {
    const h = await started();
    installTestHooks(h.store, h.core);
    const hooks = (window as unknown as { __ngfxe: { audioLatency: (s: unknown) => number | null } }).__ngfxe;
    expect(hooks.audioLatency(0.04)).toBe(0.04);
    for (const s of [0, -1, Number.NaN, Infinity, "0.04", null]) expect(hooks.audioLatency(s), String(s)).toBeNull();
    // none again, as every page has it
    expect(hooks.audioLatency(null)).toBeNull();
  });

  it("gives the test drivers each change of the phone's vibra and sound, with the machine's time its status said", async () => {
    const h = await started();
    installTestHooks(h.store, h.core);
    const hooks = (
      window as unknown as {
        __ngfxe: { edges: () => { what: string; on: boolean; first: boolean; guest_ms: number }[] };
      }
    ).__ngfxe;
    freeze();
    await settled(() => h.store.getState().powerOn("dies/ab12-0100/r3/final.nor"));
    await runningOn(h);
    // an incoming call's vibrating alert: the vibra on, at the machine's time of the status that said it
    act(() => {
      h.store.getState().phoneCommand({ cmd: "call", from: "+15551234" });
    });
    await waitFor(
      () => {
        expect(hooks.edges().some((e) => e.what === "vibra" && e.on)).toBe(true);
      },
      { timeout: 5000 },
    );
    const on = hooks.edges().find((e) => e.what === "vibra" && e.on);
    expect(on?.guest_ms).toBeGreaterThan(0);
    expect(on?.first).toBe(false);
    // the state the phone came with first, then each a change: never one state twice in a row
    for (const what of ["vibra", "sound"]) {
      const mine = hooks.edges().filter((e) => e.what === what);
      expect(mine.map((e) => e.first)).toEqual(mine.map((_, i) => i === 0));
      expect(mine.every((e, i) => i === 0 || e.on !== mine[i - 1]?.on)).toBe(true);
    }
    h.store.getState().stop();
  });

  it("gives the test drivers each download's largest progress and resume since it began, from every change of it", async () => {
    const h = await started();
    installTestHooks(h.store, h.core);
    const hooks = (
      window as unknown as { __ngfxe: { transfers: () => Record<string, { most: number; resumed: number }> } }
    ).__ngfxe;
    const note = (id: string, t: ImageTransfer) => {
      const images = h.store.getState().images;
      h.store.setState({ images: { ...images, transfers: { ...images.transfers, [id]: t } } });
    };
    // cut, resumed and ended between two readings of the page's state: each change of it kept
    note("zz-1", { kind: "running", done: 0, total: 300, resumed: 0 });
    note("zz-1", { kind: "running", done: 150, total: 300, resumed: 150 });
    note("zz-1", { kind: "running", done: 300, total: 300, resumed: 150 });
    note("zz-1", { kind: "done", key: "dies/zz-1/r3/final.nor" });
    expect(hooks.transfers()["zz-1"]).toEqual({ most: 300, resumed: 150 });
    // another download beside it is its own
    note("zz-2", { kind: "running", done: 64, total: 300, resumed: 0 });
    expect(hooks.transfers()).toEqual({ "zz-1": { most: 300, resumed: 150 }, "zz-2": { most: 64, resumed: 0 } });
    // begun again after its end: its record anew
    note("zz-1", { kind: "running", done: 0, total: 300, resumed: 0 });
    expect(hooks.transfers()["zz-1"]).toEqual({ most: 0, resumed: 0 });
  });
});
