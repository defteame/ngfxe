// SPDX-License-Identifier: MPL-2.0
// What a new phone needs to know of its flash image (`imageFacts`: a slot for a memory card, the pages its browser
// reads, the board, the version) and when: a flash image of a model still being brought up is read by its family's
// module alone, whose first listing comes a while after the module itself. Every way to a new phone asked for in
// between (an image's *Start*, a phone made at once, *Try it*'s) waits for that listing: none is made as if the phone
// had none of it.

import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FAMILIES } from "@ngfxe/core";

import { App } from "../app/App";
import { createMockCore } from "../core/mock";
import type { Core, CoreEventName, Library } from "../core/types";
import { modelPage } from "../test/app";
import { renderIn, started, until, wait, type Harness } from "../test/harness";
import { imageFacts, LISTING_WAIT_MS } from "./phones";

const FAMILY = FAMILIES[0]?.name ?? "";
const PRODUCT = FAMILIES[0]?.table.models[0]?.product ?? "";
const MODEL = FAMILIES[0]?.table.models[0]?.model ?? "";
const IMAGE = "dies/ab12-0100/r3/final.nor";
const OTHER = "images/extra-keys.nor";

/** The demo core on a page that offers a family, its flash image `IMAGE` one of that family's model with a slot for a
 *  card: listed by its model alone while today's modules run, read by the family's own, which lists it only once `list`
 *  is called (`unlisted`: it never can). */
function family({ browser = true }: { browser?: boolean } = {}) {
  const base = createMockCore({ tickMs: 20, card: "none" });
  let loaded: string | null = null;
  let list: () => void = () => undefined;
  let unlisted: () => void = () => undefined;
  const listing = new Promise<void>((ok, no) => {
    list = ok;
    unlisted = () => {
      no(new Error("the core was ended"));
    };
  });
  // a listing nobody waits for yet
  listing.catch(() => undefined);
  const why = "has no identity block: not a DCT-4 MCU image, or an encrypted one";
  const as = (lib: Library): Library => {
    const read = loaded === FAMILY;
    return {
      ...lib,
      images: lib.images.map((i) =>
        i.key !== IMAGE
          ? i
          : {
              ...i,
              model: `${MODEL} (${PRODUCT})`,
              product: PRODUCT,
              ...(read ? {} : { board: "", firmware: "?", why, variant: { name: "", trial: "not_tested" as const } }),
            },
      ),
      panels: lib.panels.map(([k, p]): [string, typeof p] => {
        if (k !== IMAGE) return [k, p];
        if (!read || !p.face) return [k, { ...p, face: null, why }];
        return [k, { ...p, face: { ...p.face, abilities: { ...p.face.abilities, html: browser } } }];
      }),
    };
  };
  const on = base.on.bind(base) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
  const core: Core = Object.assign(Object.create(base) as Core, {
    family: () => loaded,
    families: () => [FAMILY],
    setFamily: (f: string | null) => {
      loaded = f;
      return Promise.resolve();
    },
    library: async () => {
      if (loaded !== null) await listing;
      return as(await base.library());
    },
    refresh: () => {
      void listing.then(
        () => base.refresh(),
        () => undefined,
      );
    },
    on: ((event: CoreEventName, cb: (payload: unknown) => void) =>
      on(
        event,
        event === "library"
          ? (lib) => {
              cb(as(lib as Library));
            }
          : cb,
      )) as Core["on"],
  });
  return { core, list, unlisted };
}

/** That page on the model's page, the family's module loaded and its listing still to come. */
async function onItsPage(opts?: { browser?: boolean }) {
  const f = family(opts);
  const h = await started({ tickMs: 20 }, f.core);
  h.store.getState().openModel(PRODUCT);
  await until(() => h.store.getState().family === FAMILY && !h.store.getState().dspBusy);
  expect(imageFacts(h.store.getState(), IMAGE)).toBeNull();
  return { ...f, h };
}

const phones = (h: Harness) => h.store.getState().library?.phones ?? [];
const cardIn = (h: Harness, key: string | null) => phones(h).find((p) => p.key === key)?.card_slot?.card;

afterEach(() => {
  vi.useRealTimers();
});

describe("a new phone of an image its module has not listed yet", () => {
  it("has its dialog opened once the image is read: one press, kept meanwhile", async () => {
    const { h, list } = await onItsPage({ browser: false });
    const act_ = h.store.getState;
    act_().configureNew(IMAGE);
    act_().configureNew(IMAGE);
    await wait(60);
    expect(act_().flow.configuring).toBe(false);
    expect(act_().opening?.image).toBe(IMAGE);
    list();
    await until(() => act_().flow.configuring);
    expect(act_().opening).toBeNull();
    // named by its version, on its image's board, its pages converted (its browser reads WML alone)
    expect(act_().flow).toMatchObject({ image: IMAGE, board: "ab12-0100", product: PRODUCT });
    expect(act_().flow.name).toBe(`${MODEL} V 01.00`);
    expect(act_().draft.internet_content).toBe("adapted");
    const key = await act_().createPhone(false);
    expect(cardIn(h, key)).toBeGreaterThan(0);
  });

  it("is made with all it has where it is made at once", async () => {
    const { h, list } = await onItsPage({ browser: false });
    const made = h.store.getState().makeNew(IMAGE, false);
    await wait(60);
    expect(h.store.getState().flow).toMatchObject({ image: IMAGE, busy: true });
    list();
    const key = await made;
    expect(cardIn(h, key)).toBeGreaterThan(0);
    expect(phones(h).find((p) => p.key === key)?.name).toBe(`${MODEL} V 01.00`);
    expect(h.store.getState().library?.options.find(([k]) => k === key)?.[1].internet_content).toBe("adapted");
  });

  it("is made with all it has where its module was left between the dialog and its Start", async () => {
    const { h, list } = await onItsPage();
    list();
    await until(() => imageFacts(h.store.getState(), IMAGE) !== null);
    h.store.getState().configureNew(IMAGE);
    expect(h.store.getState().flow.configuring).toBe(true);
    // an import of another family's image loads that one's module
    await h.store.getState().setFamily(null);
    h.store.getState().refresh();
    await until(() => imageFacts(h.store.getState(), IMAGE) === null);
    const key = await h.store.getState().createPhone(false);
    expect(h.store.getState().family).toBe(FAMILY);
    expect(cardIn(h, key)).toBeGreaterThan(0);
  });

  it.each(["never listed", "ended"])("is not made where the images are %s, and why is said", async (how) => {
    const { h, unlisted } = await onItsPage();
    const before = phones(h).length;
    const said: string[] = [];
    h.store.subscribe((s) => {
      if (s.message?.error === true && said.at(-1) !== s.message.text) said.push(s.message.text);
    });
    if (how === "ended") unlisted();
    else vi.useFakeTimers();
    const over = async () => {
      if (how !== "ended") await vi.advanceTimersByTimeAsync(LISTING_WAIT_MS + 100);
      else await wait(20);
    };
    h.store.getState().configureNew(IMAGE);
    await over();
    expect(said).toEqual(["The phones and flash images here could not be listed. Try again."]);
    expect(h.store.getState().opening).toBeNull();
    expect(h.store.getState().flow.configuring).toBe(false);
    const made = h.store.getState().makeNew(IMAGE, false);
    await over();
    expect(await made).toBeNull();
    expect(h.store.getState().flow).toMatchObject({
      busy: false,
      error: "The phones and flash images here could not be listed. Try again.",
    });
    expect(phones(h)).toHaveLength(before);
  });

  it("opens no dialog over a page gone to meanwhile, and the next press there is served", async () => {
    const { h, list } = await onItsPage();
    h.store.getState().configureNew(IMAGE);
    h.store.getState().goHome();
    expect(h.store.getState().opening).toBeNull();
    h.store.getState().configureNew(OTHER);
    // today's image needs no other module: its dialog at once
    expect(h.store.getState().flow).toMatchObject({ configuring: true, image: OTHER });
    h.store.getState().closeNew();
    h.store.getState().openModel(PRODUCT);
    h.store.getState().configureNew(IMAGE);
    list();
    await until(() => h.store.getState().flow.configuring);
    expect(h.store.getState().flow.image).toBe(IMAGE);
  });

  it.each(["a question", "a dialog", "the palette"])(
    "leaves %s opened meanwhile as it is, without a word",
    async (what) => {
      const { h, list } = await onItsPage();
      const now = h.store.getState;
      now().configureNew(IMAGE);
      if (what === "a question") now().openAsk({ kind: "delete-image", key: IMAGE });
      else if (what === "a dialog") now().openDialog("guide");
      else now().setPalette(true);
      const over = () => ({ ask: now().ask, dialog: now().dialog, palette: now().palette });
      const opened = over();
      list();
      await until(() => now().opening === null);
      expect(imageFacts(now(), IMAGE)).not.toBeNull();
      expect(over()).toEqual(opened);
      expect(now().flow.configuring).toBe(false);
      expect(now().message).toBeNull();
    },
  );

  it("opens its dialog all the same after a question given up meanwhile", async () => {
    const { h, list } = await onItsPage();
    h.store.getState().configureNew(IMAGE);
    h.store.getState().openAsk({ kind: "delete-image", key: IMAGE });
    h.store.getState().openAsk(null);
    list();
    await until(() => h.store.getState().flow.configuring);
    expect(h.store.getState().flow.image).toBe(IMAGE);
  });

  it("waits no more for an image deleted meanwhile, and says that it is deleted alone", async () => {
    const { h, list } = await onItsPage();
    h.store.getState().configureNew(IMAGE);
    h.store.getState().openAsk({ kind: "delete-image", key: IMAGE });
    const removed = h.store.getState().removeImage(IMAGE);
    expect(h.store.getState().opening).toBeNull();
    await removed;
    expect(h.store.getState().ask).toBeNull();
    expect(h.store.getState().removedImage?.text).toMatch(/deleted|removed/);
    list();
    await wait(60);
    expect(h.store.getState().flow.configuring).toBe(false);
    expect(h.store.getState().message).toBeNull();
  });

  it("is refused in the module's words where that one cannot read the image either", async () => {
    const { h, list, core } = await onItsPage();
    const listed = core.library.bind(core);
    const why = "its flash image is damaged";
    core.library = async () => {
      const lib = await listed();
      return {
        ...lib,
        images: lib.images.map((i) => (i.key === IMAGE ? { ...i, why } : i)),
        panels: lib.panels.map(([k, p]): [string, typeof p] => [k, k === IMAGE ? { ...p, face: null, why } : p]),
      };
    };
    const refresh = vi.spyOn(core, "refresh").mockImplementation(() => undefined);
    h.store.getState().configureNew(IMAGE);
    list();
    await until(() => h.store.getState().opening === null);
    expect(h.store.getState().flow.configuring).toBe(false);
    expect(h.store.getState().message).toEqual({ text: `No phone can run it: ${why}`, error: true });
    refresh.mockRestore();
  });

  it("makes no phone of an image the library says nothing of, whatever its model", async () => {
    const h = await started({ tickMs: 20, card: "none" });
    const lib = h.store.getState().library;
    if (!lib) throw new Error("no library");
    h.store.setState({ library: { ...lib, panels: lib.panels.filter(([k]) => k !== IMAGE) } });
    const before = phones(h).length;
    expect(await h.store.getState().makeNew(IMAGE, false)).toBeNull();
    expect(h.store.getState().flow.error).toBe(
      "This flash image is not read yet. Wait a moment, then press Start again.",
    );
    await h.store.getState().startNewFrom(IMAGE);
    expect(h.store.getState().message?.text).toMatch(/^The new phone instance was not made: This flash image is not/);
    expect(phones(h)).toHaveLength(before);
  });
});

describe("a flash image's row while it is being read", () => {
  it("says so, and its Start says that it waits, the others' waiting with it", async () => {
    const f = family();
    const h = await started({ tickMs: 20 }, f.core);
    act(() => {
      h.store.getState().openModel(PRODUCT);
    });
    renderIn(h, <App />);
    const row = await screen.findByRole("listitem", { name: /, still being read$/ });
    expect(row).toHaveTextContent("Reading…");
    expect(row).not.toHaveTextContent("?");
    expect(row).not.toHaveTextContent("tested");
    const start = within(row).getByRole("button", { name: /^Start a new phone instance/ });
    expect(start).toBeEnabled();
    expect(start).not.toHaveAttribute("aria-busy");
    act(() => {
      start.click();
    });
    expect(start).toHaveAttribute("aria-busy", "true");
    expect(start).toBeEnabled();
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => {
      f.list();
    });
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" });
    expect(dialog).toHaveTextContent("V 01.00");
    await waitFor(() => {
      expect(h.store.getState().opening).toBeNull();
    });
  });

  it("keeps the other images' Start waiting", async () => {
    const { h } = await modelPage(undefined, { mock: { tickMs: 20 } });
    const starts = () =>
      [...document.querySelectorAll<HTMLButtonElement>("[data-image] button[data-start-new]")].map((b) => [
        b.closest("[data-image]")?.getAttribute("data-key") === IMAGE,
        b.disabled,
        b.getAttribute("aria-busy"),
      ]);
    expect(starts().every(([, off, busy]) => off === false && busy === null)).toBe(true);
    act(() => {
      h.store.setState({ opening: { image: IMAGE } });
    });
    expect(starts().filter(([mine]) => mine)).toEqual([[true, false, "true"]]);
    expect(starts().filter(([mine]) => !mine).length).toBeGreaterThan(0);
    expect(
      starts()
        .filter(([mine]) => !mine)
        .every(([, off, busy]) => off === true && busy === null),
    ).toBe(true);
  });
});
