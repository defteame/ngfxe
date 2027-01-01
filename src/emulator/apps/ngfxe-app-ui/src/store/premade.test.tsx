// SPDX-License-Identifier: MPL-2.0
// The registry's flash images' slice over `@ngfxe/core`'s mock and its offer (`MOCK_IMAGES`: one in storage, one to
// fetch, one made by another machine behaviour), and the retired configuration links' notice.

import { MOCK_IMAGES } from "@ngfxe/core/mock";
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "../app/App";
import { createMockCore } from "../core/mock";
import type { ImageOffer, Core, RegistryRow } from "../core/types";
import { fromRetiredLink, RETIRED } from "../app/retired";
import { ngMock, renderIn, running, started, until, wait } from "../test/harness";
import { catalogRows, imageSize } from "./premade";
import { REGISTRY_BANNER, RegistryBanner } from "../features/new-phone/RegistryBanner";
import { resolveFlags, setPage } from "../core/flags";

describe("the ready-made images' slice", () => {
  it("is neither asked nor shown with its kill switch off (the flag images.premade)", async () => {
    const off = {
      schema: "ngfxe.env/1",
      env: "dev",
      public: false,
      overrides: "any" as const,
      flags: { "images.premade": false },
    };
    setPage(off, resolveFlags("", off, null));
    try {
      const h = await started(undefined, ngMock());
      await h.store.getState().listImages();
      expect(h.store.getState().images).toMatchObject({ shown: false, catalog: null, loading: false });
    } finally {
      setPage(null, resolveFlags("", null, null));
    }
  });

  it("lists the catalogue once a server answers", async () => {
    const h = await started(undefined, ngMock());
    expect(h.store.getState().images.shown).toBe(false);
    await h.store.getState().listImages();
    const { images } = h.store.getState();
    expect(images.shown).toBe(true);
    expect(images.error).toBeNull();
    const rows = catalogRows(images.catalog);
    expect(rows.map((r) => r.id).sort()).toEqual(Object.values(MOCK_IMAGES).sort());
    expect(rows.find((r) => r.id === MOCK_IMAGES.here)).toMatchObject({ action: "power_on" });
    expect(rows.find((r) => r.id === MOCK_IMAGES.fetch)).toMatchObject({ action: "download", key: null });
    expect(rows.find((r) => r.id === MOCK_IMAGES.other)?.note).not.toBeNull();
  });

  it("counts each flash memory of an image once: a registry's row has their sum", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().listImages();
    const s = h.store.getState();
    const row = catalogRows(s.images.catalog).find((r) => r.id === MOCK_IMAGES.here);
    if (row?.key == null) throw new Error("no registry image here");
    expect(imageSize(s, { key: row.key, size: 3, media: 2 })).toBe(row.size);
    // an image of the person's own: its file, and the medium kept beside it
    expect(imageSize(s, { key: "images/own.nor", size: 3, media: 2 })).toBe(5);
    expect(imageSize(s, { key: "images/own.nor", size: 3 })).toBe(3);
  });

  it("fetches an image: its progress, then a phone made from the flash image it became, and started", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().listImages();
    const seen: string[] = [];
    const stop = h.store.subscribe((s) => {
      const t = s.images.transfers[MOCK_IMAGES.fetch];
      if (t && seen.at(-1) !== t.kind) seen.push(t.kind);
    });
    await h.store.getState().fetchImage(MOCK_IMAGES.fetch, false);
    stop();
    expect(seen[0]).toBe("running");
    expect(seen.at(-1)).toBe("done");
    const row = catalogRows(h.store.getState().images.catalog).find((r) => r.id === MOCK_IMAGES.fetch);
    expect(row).toMatchObject({ action: "power_on" });
    const key = row?.key ?? "";
    expect(key).toMatch(/^dies\/.+\/r3\/final\.nor$/);
    expect(h.store.getState().library?.images.some((i) => i.key === key)).toBe(true);
    // the model's page's Start: the new phone's name, then the dialog's Start
    h.store.getState().configureNew(key);
    h.store.getState().setFlow({ name: "Fetched" });
    await h.store.getState().createPhone(true);
    await running(h);
    const phone = h.store.getState().phone?.key ?? "";
    expect(phone).toMatch(/^phone:/);
    expect(h.store.getState().library?.phones.find((p) => p.key === phone)).toMatchObject({
      name: "Fetched",
      image: key,
    });
  });

  it("opens the new phone's dialog once the image is listed as it was read, not by what was in its place", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().listImages();
    const core = h.core as Core & { fetchImage: NonNullable<Core["fetchImage"]> };
    const fetch = core.fetchImage.bind(core);
    const looking = (busy: boolean) => {
      const { library } = h.store.getState();
      if (library) h.store.setState({ library: { ...library, busy } });
    };
    // the desktop's: the download over, the look at the images begun
    core.fetchImage = async (id, replace) => {
      const key = await fetch(id, replace);
      looking(true);
      return key;
    };
    const done = h.store.getState().fetchThen(MOCK_IMAGES.fetch, true, "configure");
    await until(() => h.store.getState().library?.busy === true);
    await wait(150);
    expect(h.store.getState().flow.configuring).toBe(false);
    looking(false);
    await done;
    expect(h.store.getState().flow).toMatchObject({
      configuring: true,
      image:
        h.store.getState().images.transfers[MOCK_IMAGES.fetch]?.kind === "done" ? "dies/mock-0020/r3/final.nor" : "",
    });
  });

  it("cancels a download and says so", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().listImages();
    const done = h.store.getState().fetchImage(MOCK_IMAGES.fetch, false);
    h.store.getState().cancelImage(MOCK_IMAGES.fetch);
    await done;
    expect(h.store.getState().images.transfers[MOCK_IMAGES.fetch]).toEqual({ kind: "cancelled" });
    expect(catalogRows(h.store.getState().images.catalog).find((r) => r.id === MOCK_IMAGES.fetch)?.action).toBe(
      "download",
    );
  });

  it("shows no catalogue without an image server, and says why a later listing failed", async () => {
    // a core that serves no images
    const noImages: Core = createMockCore();
    delete noImages.catalog;
    const demo = await started(undefined, noImages);
    await demo.store.getState().listImages();
    expect(demo.store.getState().images.shown).toBe(false);
    // a core whose server does not answer: no section
    const none: ImageOffer = { server: "", source: "", made: "", summary: "", error: "no image server", groups: [] };
    const bare = { ...createMockCore(), catalog: () => Promise.resolve(none) };
    const h = await started(undefined, bare);
    await h.store.getState().listImages();
    expect(h.store.getState().images).toMatchObject({ shown: false, error: "no image server" });
    // one that answered, then did not: the section stays, with the offer before and why
    const ok = await started(undefined, ngMock());
    await ok.store.getState().listImages();
    const before = ok.store.getState().images.catalog;
    const core = ok.core as Core & { catalog: NonNullable<Core["catalog"]> };
    core.catalog = () => Promise.resolve({ ...none, error: "the server answered 503" });
    await ok.store.getState().listImages();
    expect(ok.store.getState().images).toMatchObject({
      shown: true,
      error: "the server answered 503",
      catalog: before,
    });
  });

  it("says when the library does not list an image yet", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn("dies/nosuch/r3/final.nor");
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().message?.error).toBe(true);
  });
});

describe("the retired configuration links", () => {
  it("are known by the server's redirect or their own path, and said at the top of Home", async () => {
    expect(fromRetiredLink("/", "?notice=link-retired")).toBe(true);
    expect(fromRetiredLink("/c/abc123", "")).toBe(true);
    expect(fromRetiredLink("/c", "")).toBe(true);
    expect(fromRetiredLink("/", "")).toBe(false);
    expect(fromRetiredLink("/co", "?notice=other")).toBe(false);
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    act(() => {
      h.store.getState().setBanner(RETIRED);
    });
    const said = screen.getByText(RETIRED).closest<HTMLElement>('[role="status"]');
    if (said === null) throw new Error("no notice");
    await userEvent.setup().click(within(said).getByRole("button", { name: "Close the message" }));
    expect(screen.queryByText(RETIRED)).toBeNull();
  });
});

describe("a model's firmware in the registry", () => {
  it("draws the catalogue, a download, then Start: the new phone's dialog", async () => {
    const h = await started(undefined, ngMock());
    renderIn(h, <App />);
    const user = userEvent.setup();
    // no phones yet: the gallery alone; the model whose offer has the row
    const gallery = await screen.findByRole("list", { name: "Start new" });
    await until(() => h.store.getState().images.catalog !== null);
    const product = h.store
      .getState()
      .images.catalog?.groups.find((g) => g.rows.some((r) => r.id === MOCK_IMAGES.fetch))?.product;
    await user.click(
      first(
        within(gallery)
          .getAllByRole("button")
          .filter((b) => b.getAttribute("data-product") === product),
      ),
    );
    // Start on the row not here: got first, then the new phone's dialog
    const fetchRow = await waitRow(MOCK_IMAGES.fetch);
    await user.click(within(fetchRow).getByRole("button", { name: /^Download and start a new phone instance from/ }));
    await until(() => h.store.getState().images.transfers[MOCK_IMAGES.fetch]?.kind === "done");
    expect(await screen.findByRole("dialog", { name: /^New / }, { timeout: 5000 })).toBeInTheDocument();
    expect(h.store.getState().flow.image).toMatch(/^dies\//);
  });

  it("says so on a core without images", async () => {
    const core = createMockCore({ tickMs: 20 });
    const ready = core.ready.bind(core);
    core.ready = async () => {
      const r = await ready();
      return { ...r, capabilities: r.capabilities.filter((c) => c !== "premade") };
    };
    const h = await started(undefined, core);
    renderIn(h, <App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Photo Phone (CD-34)" }));
    // New from image (the default) says why there is none, and still takes an image file
    expect(await screen.findByText("No registry.")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "New from flash image" })).toHaveAttribute("aria-selected", "true");
  });
});

/** The first of elements found (one at least). */
function first(els: HTMLElement[]): HTMLElement {
  const [el] = els;
  if (!el) throw new Error("none found");
  return el;
}

/** An offer row by its image's id, once drawn. */
async function waitRow(id: string): Promise<HTMLElement> {
  const find = () => document.querySelector<HTMLElement>(`[data-image="${id}"]`);
  await until(() => find() !== null);
  const el = find();
  if (el === null) throw new Error(`no row ${id}`);
  return el;
}

describe("the desktop's registry: off until turned on, its banner, its settings", () => {
  /** A desktop-like core: it keeps the registries itself, with their settings (ngfxe's on or off once chosen, the
   *  banner closed, the registries added, each on or off, in order), and counts what it asks of them. */
  function desktopCore(): { core: Core; asked: unknown[]; listed: () => number } {
    const core = createMockCore();
    const asked: unknown[] = [];
    let lists = 0;
    const ready = core.ready.bind(core);
    core.ready = async () => {
      const r = await ready();
      return { ...r, capabilities: [...r.capabilities, "image_server"] };
    };
    const mine = "https://files.ngfxe.com/registry.json";
    let kept: { enabled: boolean | null; closed: boolean; order: string[]; on: Record<string, boolean> } = {
      enabled: null,
      closed: false,
      order: ["ngfxe"],
      on: {},
    };
    const rowOf = (id: string): RegistryRow => {
      const ngfxe = id === "ngfxe";
      const enabled = ngfxe ? kept.enabled === true : kept.on[id] !== false;
      return {
        id,
        url: ngfxe ? mine : id,
        name: ngfxe ? "ngfxe's registry" : id,
        host: ngfxe ? "files.ngfxe.com" : id,
        enabled,
        ...(ngfxe ? { ngfxe: true } : {}),
        signed: enabled ? (ngfxe ? "signed by ngfxe's key 0000 1111 2222 3333" : "unsigned") : "",
        key: "",
        status: enabled ? "1 flash image" : "off",
      };
    };
    const list = core.catalog?.bind(core);
    const answer = async (): Promise<ImageOffer> => {
      const registries = kept.order.map(rowOf);
      const base = { server: mine, default_server: mine, registries };
      const banner = kept.enabled === null && !kept.closed;
      if (!registries.some((r) => r.enabled)) {
        return { ...base, off: true, banner, source: "", made: "", summary: "", error: null, groups: [] };
      }
      lists += 1;
      return { ...(await (list ? list() : Promise.reject(new Error("no catalogue")))), ...base, banner };
    };
    core.catalog = () => answer();
    core.imageSource = (s) => {
      asked.push(s);
      kept = {
        ...kept,
        enabled: s.enabled ?? kept.enabled,
        closed: s.banner === false ? true : kept.closed,
      };
      const c = s.change;
      if (c?.kind === "add") kept.order = [...kept.order, c.url];
      if (c?.kind === "remove") kept.order = kept.order.filter((id) => id !== c.id);
      if (c?.kind === "enable") kept.on = { ...kept.on, [c.id]: c.enabled };
      if (c?.kind === "move") {
        const rest = kept.order.filter((id) => id !== c.id);
        kept.order = [...rest.slice(0, c.to), c.id, ...rest.slice(c.to)];
      }
      return answer();
    };
    return { core, asked, listed: () => lists };
  }

  it("a new app: off, nothing asked of the registry, the banner offered; Enable turns it on and the list loads", async () => {
    const { core, asked, listed } = desktopCore();
    const h = await started(undefined, core);
    await h.store.getState().listImages();
    expect(h.store.getState().images.catalog).toMatchObject({ off: true, banner: true, groups: [] });
    expect(h.store.getState().images.shown).toBe(false);
    expect(listed()).toBe(0);
    const { container } = renderIn(h, <RegistryBanner />);
    const banner = container.querySelector("[data-registry-banner]");
    expect(banner).toHaveTextContent(REGISTRY_BANNER);
    expect(REGISTRY_BANNER).toBe(
      "Enable pre-built flash images from ngfxe's registry (files.ngfxe.com)? Change this later in Settings › Registries…",
    );
    await userEvent.setup().click(screen.getByRole("button", { name: "Enable" }));
    await until(() => h.store.getState().images.catalog?.off !== true);
    expect(asked).toEqual([{ enabled: true }]);
    expect(listed()).toBe(1);
    expect(catalogRows(h.store.getState().images.catalog).length).toBeGreaterThan(0);
    expect(h.store.getState().images.shown).toBe(true);
    expect(container.querySelector("[data-registry-banner]")).toBeNull();
  });

  it("the banner closed by its ×: gone for good, the registry still off and asking nothing", async () => {
    const { core, asked, listed } = desktopCore();
    const h = await started(undefined, core);
    await h.store.getState().listImages();
    const { container } = renderIn(h, <RegistryBanner />);
    await userEvent.setup().click(screen.getByRole("button", { name: "Close" }));
    await until(() => h.store.getState().images.catalog?.banner !== true);
    expect(asked).toEqual([{ banner: false }]);
    expect(container.querySelector("[data-registry-banner]")).toBeNull();
    await h.store.getState().listImages();
    expect(h.store.getState().images.catalog).toMatchObject({ off: true, banner: false });
    expect(listed()).toBe(0);
  });

  it("on and off in the settings: the section with it, the banner no more once chosen", async () => {
    const { core, asked } = desktopCore();
    const h = await started(undefined, core);
    await h.store.getState().listImages();
    expect(h.store.getState().images.shown).toBe(false);
    const on = await h.store.getState().setImageSource({ enabled: true });
    expect(on?.off).toBeFalsy();
    expect(h.store.getState().images.shown).toBe(true);
    const off = await h.store.getState().setImageSource({ enabled: false });
    expect(off).toMatchObject({ off: true, banner: false });
    expect(h.store.getState().images).toMatchObject({ shown: false, error: null });
    expect(asked).toEqual([{ enabled: true }, { enabled: false }]);
  });

  it("the dialog, every registry off: an address refused says why, and stays in its field", async () => {
    const { core } = desktopCore();
    const why = "A registry's address begins with https://";
    const list = core.catalog?.bind(core) ?? (() => Promise.reject(new Error("no catalogue")));
    core.imageSource = async () => ({ ...(await list()), error: why });
    const h = await started(undefined, core);
    await h.store.getState().listImages();
    expect(h.store.getState().images.catalog).toMatchObject({ off: true });
    renderIn(h, <App />);
    act(() => {
      h.store.getState().openDialog("image-source");
    });
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText("Registry address"), "nonsense");
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(await screen.findByText(new RegExp(why))).toBeInTheDocument();
    expect(screen.getByLabelText("Registry address")).toHaveValue("nonsense");
  });

  it("the dialog: ngfxe's off as kept, its words; a registry added, moved and removed; the code never shown", async () => {
    const { core, asked } = desktopCore();
    const h = await started(undefined, core);
    await h.store.getState().listImages();
    renderIn(h, <App />);
    act(() => {
      h.store.getState().openDialog("image-source");
    });
    const user = userEvent.setup();
    const ngfxe = await screen.findByRole("switch", { name: "ngfxe's registry" });
    expect(ngfxe).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText("Pre-built flash images from ngfxe's registry (files.ngfxe.com).")).toBeInTheDocument();
    // a registry added: on at once, ngfxe's still not chosen and its banner still offered
    await user.type(screen.getByLabelText("Registry address"), "D:/my images");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await until(() => (h.store.getState().images.catalog?.registries ?? []).length === 2);
    expect(asked.at(-1)).toEqual({ change: { kind: "add", url: "D:/my images", key: "" } });
    expect(h.store.getState().images.catalog).toMatchObject({ banner: true });
    expect(screen.getByLabelText("Registry address")).toHaveValue("");
    const mine = await screen.findByRole("switch", { name: "D:/my images" });
    expect(mine).toHaveAttribute("aria-checked", "true");
    // ngfxe's turned on by its switch; then the added one moved first by its menu
    await user.click(ngfxe);
    await until(() => asked.length === 2);
    expect(asked.at(-1)).toEqual({ enabled: true });
    await user.click(screen.getByRole("button", { name: "Actions for D:/my images" }));
    await user.click(await screen.findByRole("menuitem", { name: "Move up" }));
    await until(() => asked.length === 3);
    expect(asked.at(-1)).toEqual({ change: { kind: "move", id: "D:/my images", to: 0 } });
    await until(() => h.store.getState().images.catalog?.registries?.[0]?.id === "D:/my images");
    // no access code is asked for: a registry is asked by its address alone
    expect(screen.queryByLabelText("Access code")).toBeNull();
    // removed by its menu: ngfxe's own has no Remove
    await user.click(screen.getByRole("button", { name: "Actions for D:/my images" }));
    await user.click(await screen.findByRole("menuitem", { name: "Remove" }));
    await until(() => (h.store.getState().images.catalog?.registries ?? []).length === 1);
    expect(asked.at(-1)).toEqual({ change: { kind: "remove", id: "D:/my images" } });
    await user.click(screen.getByRole("button", { name: "Actions for ngfxe's registry" }));
    expect(await screen.findByRole("menuitem", { name: "Move down" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Remove" })).toBeNull();
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Done" }));
    await until(() => h.store.getState().dialog === null);
  });

  it("a registry whose last read failed: one quiet line under the banner's place, the banner itself not offered", async () => {
    const { core } = desktopCore();
    const h = await started(undefined, core);
    await h.store.getState().setImageSource({ enabled: true });
    const was = h.store.getState().images;
    if (was.catalog === null) throw new Error("no catalogue");
    const failed: RegistryRow = {
      id: "https://r.example/registry.json",
      url: "https://r.example/registry.json",
      name: "r.example",
      host: "r.example",
      enabled: true,
      signed: "",
      key: "",
      status: "the network did not answer -- the list it gave before is kept (1 flash image)",
      failed: true,
    };
    const registries = [...(was.catalog.registries ?? []), failed];
    act(() => {
      h.store.setState({ images: { ...was, catalog: { ...was.catalog, registries } as ImageOffer } });
    });
    const { container } = renderIn(h, <RegistryBanner />);
    expect(container.querySelector("[data-registry-banner]")).toBeNull();
    expect(container.querySelectorAll("[data-registry-note]")).toHaveLength(1);
    expect(container.querySelector("[data-registry-note]")).toHaveTextContent(
      "r.example: the network did not answer -- the list it gave before is kept (1 flash image)",
    );
  });

  it("a browser's core keeps no settings: nothing asked, no banner", async () => {
    const h = await started(undefined, ngMock());
    expect(await h.store.getState().setImageSource({ enabled: false })).toBeNull();
    await h.store.getState().listImages();
    expect(h.store.getState().images.catalog?.banner).toBeUndefined();
  });
});
