// SPDX-License-Identifier: MPL-2.0
// Home with a phone and a flash image of every model still being brought up, whichever of them was opened last: the
// page runs one family's module at a time, and that core reads none of the other family's images. Each phone keeps its
// name, its facts and Start, which loads the phone's own module first, and no file is said to be one no phone runs.
// Where the page does not offer the models, each says that it is not in this version, and nothing more.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FAMILIES, withFamilies } from "@ngfxe/core";

import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import type { Core, CoreEventName, ImageCard, Library, PhoneCard, PhoneOptions } from "../../core/types";
import { modelsOf } from "../../model/library/models";
import { renderIn, started, until } from "../../test/harness";

/** Every model still being brought up, its family's name with it. */
const HELD = FAMILIES.flatMap((f) => f.table.models.map((m) => ({ ...m, family: f.name })));
const OFFERED = FAMILIES.map((f) => f.name);

const phoneKey = (product: string) => `phone:my-${product.toLowerCase()}`;
const imageKey = (product: string) => `images/${product.toLowerCase()}.nor`;
const phoneName = (model: string) => `My ${model.replace("Nokia ", "")}`;
const notHere = (model: string) => `The ${model.replace("Nokia ", "")} isn't available in this version of ngfxe yet.`;

/** The demo core on a page that offers `offered`, running the module of `family`, its library holding a phone and an
 *  image of each model of `HELD` as that module lists them: its own family's read, the others' by their models alone,
 *  with why they do not run here. */
async function holding(offered: readonly string[], family: string | null) {
  const base = createMockCore({ tickMs: 20 });
  const today = await base.library();
  const phone = today.phones[0];
  const image = today.images.find((i) => i.why === null);
  const panel = today.panels.find(([k]) => k === image?.key)?.[1];
  if (!phone || !image || !panel) throw new Error("the demo core lists no phone made of a runnable image");
  let loaded = family;
  const asked: (string | null)[] = [];
  const opened: (string | null)[][] = [];
  let loads = Promise.resolve();
  let lists = Promise.resolve();
  /** The next module loads until `loadedNow`, and its library is listed at `listedNow`, to all who asked at once. */
  const slowly = () => {
    let loadedNow: () => void = () => undefined;
    let listedNow: () => void = () => undefined;
    loads = new Promise<void>((ok) => (loadedNow = ok));
    const listing = new Promise<void>((ok) => (listedNow = ok));
    void loads.then(() => (lists = listing));
    return { loadedNow: () => loadedNow(), listedNow: () => listedNow() };
  };
  const phoneOf = (m: (typeof HELD)[number]): PhoneCard => {
    const read = m.family === loaded;
    return {
      ...phone,
      key: phoneKey(m.product),
      name: phoneName(m.model),
      model: `${m.model} (${m.product})`,
      product: m.product,
      board: read ? (m.revisions[0]?.board ?? "") : "",
      revision: "",
      firmware: read ? "05.50" : "?",
      image: null,
      snapshots: 0,
      memory: true,
      files: false,
      why: read ? null : notHere(m.model),
    };
  };
  const imageOf = (m: (typeof HELD)[number]): ImageCard => {
    const read = m.family === loaded;
    return {
      ...image,
      key: imageKey(m.product),
      model: `${m.model} (${m.product})`,
      product: m.product,
      build: "",
      firmware: read ? "05.50" : "?",
      used_by: [],
      why: read ? null : notHere(m.model),
    };
  };
  const listed = (lib: Library): Library => ({
    ...lib,
    phones: [...lib.phones, ...HELD.map(phoneOf)],
    images: [...lib.images, ...HELD.map(imageOf)],
    panels: [
      ...lib.panels,
      ...HELD.filter((m) => m.family === loaded).flatMap((m): Library["panels"] => [
        [phoneKey(m.product), panel],
        [imageKey(m.product), panel],
      ]),
    ],
  });
  const on = base.on.bind(base) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
  const core: Core = Object.assign(Object.create(base) as Core, {
    family: () => loaded,
    families: () => offered,
    setFamily: async (f: string | null) => {
      asked.push(f);
      await loads;
      loaded = f;
    },
    firmware: async () => withFamilies(await base.firmware(), offered),
    library: async () => {
      await lists;
      return listed(await base.library());
    },
    on: ((event: CoreEventName, cb: (payload: unknown) => void) =>
      on(
        event,
        event === "library"
          ? (lib) => {
              cb(listed(lib as Library));
            }
          : cb,
      )) as Core["on"],
    open: (key: string, options: PhoneOptions) => {
      opened.push([loaded, key]);
      return base.open(phone.key, options);
    },
  });
  return { core, asked, opened, slowly };
}

/** Home of that page, its saved instances listed. */
async function home(offered: readonly string[], family: string | null) {
  const held = await holding(offered, family);
  const h = await started({ tickMs: 20 }, held.core);
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  return { ...held, h };
}

afterEach(() => {
  Reflect.deleteProperty(navigator, "locks");
});

const row = (model: string) => screen.findByRole("listitem", { name: phoneName(model) });

describe("Home with the phones of two families' modules", () => {
  it("knows models of more than one family", () => {
    expect(new Set(HELD.map((m) => m.family)).size).toBeGreaterThan(1);
    expect(HELD.map((m) => m.model)).toEqual([
      "Nokia 6230",
      "Nokia 6600",
      "Nokia 7610",
      "Nokia 7710",
      "Nokia 9500 Communicator",
    ]);
  });

  it.each(HELD)("shows every phone with its name and Start where the $model was opened last", async ({ family }) => {
    const { h } = await home(OFFERED, family);
    for (const m of HELD) {
      const it = await row(m.model);
      expect(within(it).getByRole("button", { name: `Start ${phoneName(m.model)}` })).toBeEnabled();
      expect(it).toHaveTextContent(`${m.model} (${m.product})`);
      expect(it).not.toHaveTextContent(/Cannot start|isn't available|\?/);
      expect(within(it).queryByRole("note")).toBeNull();
    }
    // the images: none among the files no phone runs, each counted for its model
    expect(screen.queryByText("Files no phone can run")).toBeNull();
    const counted = modelsOf(h.store.getState()).filter((o) => HELD.some((m) => m.product === o.product));
    expect(counted.map((o) => [o.model, o.images, o.phones])).toEqual(HELD.map((m) => [m.model, 1, 1]));
  });

  it.each(HELD.flatMap((last) => HELD.map((m) => ({ last: last.model, family: last.family, m, model: m.model }))))(
    "starts the $model on its own module where the $last was opened last",
    async ({ family, m }) => {
      const user = userEvent.setup();
      const { asked, opened } = await home(OFFERED, family);
      await user.click(within(await row(m.model)).getByRole("button", { name: `Start ${phoneName(m.model)}` }));
      await waitFor(() => {
        expect(opened).toEqual([[m.family, phoneKey(m.product)]]);
      });
      expect(asked).toEqual(m.family === family ? [] : [m.family]);
    },
  );

  it("takes Start again after its module did not load", async () => {
    const user = userEvent.setup();
    const [last, other] = [HELD[0], HELD.find((m) => m.family !== HELD[0]?.family)];
    if (!last || !other) throw new Error("no two families");
    const { h, core, opened } = await home(OFFERED, last.family);
    const act = h.store.getState;
    const loads = vi.spyOn(core, "setFamily").mockImplementationOnce(() => Promise.reject(new Error("not loaded")));
    const start = async () =>
      user.click(within(await row(other.model)).getByRole("button", { name: `Start ${phoneName(other.model)}` }));
    await start();
    await until(() => loads.mock.calls.length === 1 && act().starting === null && !act().dspBusy);
    expect(opened).toEqual([]);
    expect(act().message?.error).toBe(true);
    await start();
    await until(() => opened.length === 1);
    expect(opened).toEqual([[other.family, phoneKey(other.product)]]);
  });

  // the first press is what happens, once: what is pressed before the phone's module has its library does nothing more
  it.each(["Start", "Configure"])("does one thing where more is pressed after %s", async (first) => {
    // a browser with Web Locks: whether another tab runs the phone is asked at its Start
    Object.defineProperty(navigator, "locks", {
      configurable: true,
      value: { query: () => Promise.resolve({ held: [] }) },
    });
    const user = userEvent.setup();
    const [last, other] = [HELD[0], HELD.find((m) => m.family !== HELD[0]?.family)];
    const third = HELD.find((m) => m.family === other?.family && m !== other);
    if (!last || !other || !third) throw new Error("no two families, one of two models");
    const { h, asked, opened, slowly } = await home(OFFERED, last.family);
    const act = h.store.getState;
    const start = async (m: (typeof HELD)[number]) => {
      // the row pressed says that it starts
      const name = new RegExp(`^Start(ing)? ${phoneName(m.model)}…?$`);
      await user.click(within(await row(m.model)).getByRole("button", { name }));
    };
    const configure = () => {
      act().openSheet({ kind: "configure", key: phoneKey(other.product) });
      act().configureNew(imageKey(third.product));
    };
    const { loadedNow, listedNow } = slowly();
    if (first === "Start") {
      // the phone before is still being closed: a Start waits for it
      h.store.setState({ closing: true });
      for (const m of [other, other, third]) await start(m);
      h.store.setState({ closing: false });
    } else act().openSheet({ kind: "configure", key: phoneKey(other.product) });
    await until(() => act().dspBusy);
    configure();
    loadedNow();
    await until(() => !act().dspBusy);
    for (const m of [other, third]) await start(m);
    configure();
    listedNow();
    await until(() => act().phone !== null || act().sheet !== null);
    // past the wait of whatever was pressed after it
    await new Promise((ok) => setTimeout(ok, 100));
    expect(asked).toEqual([other.family]);
    expect(opened).toEqual(first === "Start" ? [[other.family, phoneKey(other.product)]] : []);
    expect(act().phone?.key).toBe(first === "Start" ? phoneKey(other.product) : undefined);
    expect(act().sheet?.kind).toBe(first === "Start" ? undefined : "configure");
    expect(act().flow.configuring).toBe(false);
  });

  it("offers Start where a phone of the other module has no snapshots, and loads its module for Configure", async () => {
    const user = userEvent.setup();
    const [last, other] = [HELD[0], HELD.find((m) => m.family !== HELD[0]?.family)];
    if (!last || !other) throw new Error("no two families");
    const { h, asked } = await home(OFFERED, last.family);
    const act = h.store.getState;
    const menu = async (item: RegExp) => {
      await user.click(screen.getByRole("button", { name: `Actions for ${phoneName(other.model)}` }));
      await user.click(await screen.findByRole("menuitem", { name: item }));
    };
    await menu(/Snapshots/);
    expect(await screen.findByRole("button", { name: `Start ${phoneName(other.model)}` })).toBeEnabled();
    expect(asked).toEqual([]);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await menu(/Configure/);
    await until(() => act().sheet?.kind === "configure");
    expect(asked).toEqual([other.family]);
    // and for a new phone of its image
    await act().setFamily(last.family);
    act().openSheet(null);
    act().configureNew(imageKey(other.product));
    await until(() => act().flow.configuring);
    expect(asked).toEqual([other.family, last.family, other.family]);
    expect(act().flow.image).toBe(imageKey(other.product));
  });

  it("says of a phone it does not offer that its model is not in this version, and offers no Start", async () => {
    const { h } = await home([], null);
    for (const m of HELD) {
      const it = await row(m.model);
      expect(within(it).getByRole("note")).toHaveTextContent(new RegExp(`^${notHere(m.model)}$`));
      expect(within(it).queryByRole("button", { name: /^Start/ })).toBeNull();
      expect(it).toHaveTextContent(m.model);
    }
    const files = await screen.findByRole("list", { name: "Files no phone can run" });
    for (const m of HELD) expect(within(files).getByText(notHere(m.model))).toBeInTheDocument();
    expect(files).not.toHaveTextContent("No phone can run it");
    await h.store.getState().startPhone(phoneKey(HELD[0]?.product ?? ""));
    expect(h.store.getState().message?.text).toBe(notHere(HELD[0]?.model ?? ""));
  });
});
