// SPDX-License-Identifier: MPL-2.0
// A phone still being brought up whose content is not shown, and which takes none yet: each place that would
// offer it says so, by the model's name, and nothing is queued. Once the core gives it a way in or reads its files, the
// same places offer it as on every other phone.

import { FAMILIES } from "@ngfxe/core";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { formatSize } from "@ngfxe/ui-kit/format";
import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import type { ContentView, Core, CoreEventName, Face } from "../../core/types";
import { dropWords } from "../../store/content";
import { imageSize } from "../../store/premade";
import { runningPhone } from "../../test/app";
import { renderIn, started, type Harness } from "../../test/harness";
import { itemsFor } from "./registry/commands";

const PRODUCT = FAMILIES[0]?.table.models[0]?.product ?? "";
const MODEL = "Nokia 6230";
const NONE = `ngfxe can't show the ${MODEL}'s content or install any on it yet.`;

/** The running phone as one of the family's, with `face`'s ways in and files. */
function asEarly(h: Harness, face: Pick<Face, "send_ways" | "files">): void {
  const { library, phone } = h.store.getState();
  if (!library || !phone) throw new Error("no phone runs");
  const phones = library.phones.map((p) =>
    p.key === phone.key ? { ...p, product: PRODUCT, model: `${MODEL} (${PRODUCT})` } : p,
  );
  h.store.setState({ library: { ...library, phones }, phone: { ...phone, face: { ...phone.face, ...face } } });
}

/** What the uploader's line says of a phone of two flash memories, by what its second holds: with both files, and with the
 *  image's alone. */
const GALLERY = {
  both: "Both of its flash memories: the NOR, and the NAND with the Gallery.",
  one: "One of its two flash memories, the NOR. The Gallery is in the other, the NAND, so it starts empty. To keep the Gallery, add both files together.",
};
const SYSTEM = {
  both: "Both of its flash memories: the NOR, and the NAND with its software and your files.",
  one: "One of its two flash memories, the NOR. The phone doesn't start without the other, the NAND, which has its software and your files. Add both files together.",
};

/** A queue with one item the core refused, as the desktop's core tells it of a file dropped on its window. */
const QUEUED: ContentView = {
  phone: "Demo Phone",
  items: [
    {
      id: 1,
      files: ["card.vcf"],
      title: "card.vcf",
      kind: "a business card",
      bytes: 90,
      routes: [],
      route: null,
      stage: {
        stage: "refused",
        words: "it does not take a business card",
        by: "check",
        why: "other",
        left: false,
      },
      warnings: [],
    },
  ],
};

/** The core's `on`, and the host's own word of its queue to those who listen for it. */
function heard(core: Core): { on: Core["on"]; host: (view: ContentView) => void } {
  const real = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
  const listeners: ((view: ContentView) => void)[] = [];
  const on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
    if (event === "content") listeners.push(cb);
    return real(event, cb);
  }) as Core["on"];
  return {
    on,
    host: (view) => {
      for (const l of listeners) l(view);
    },
  };
}

const jar = () => new File([new Uint8Array([0x50, 0x4b, 3, 4])], "Game.jar");

describe("a phone still being brought up", () => {
  it("says that it takes no content yet, in Actions, the menus and the drop's words, and queues nothing", async () => {
    const core = createMockCore({ tickMs: 20, queue: true });
    const { on, host } = heard(core);
    core.on = on;
    const h = await runningPhone("phone:extra-keys", { core });
    const install = vi.fn<NonNullable<Harness["core"]["install"]>>();
    h.core.install = install;
    const ways = h.store.getState().phone?.face.send_ways ?? [];
    expect(ways.length).toBeGreaterThan(0);
    act(() => {
      h.store.setState({ content: { ...h.store.getState().content, available: true } });
      asEarly(h, { send_ways: [], files: false });
      h.store.getState().setMenu(true, "actions");
    });
    expect(within(screen.getByRole("region", { name: "Phone content" })).getByText(NONE)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Install content…" })).toBeNull();
    const items = () =>
      itemsFor("menubar", { s: h.store.getState(), immersive: false, narrow: false, links: { site: null } })
        .flatMap((g) => g.items)
        .filter((i) => ["install", "queue", "phone-files", "export-files"].includes(i.id))
        .map((i) => [i.id, i.disabled === true, i.hint ?? null]);
    expect(items()).toEqual([
      ["install", true, `Not on the ${MODEL} yet`],
      ["phone-files", true, `Not on the ${MODEL} yet`],
    ]);
    expect(dropWords(h.store.getState(), "content").title).toBe(`Nothing can be installed on the ${MODEL} yet`);
    act(() => {
      h.store.getState().installFiles([jar()]);
    });
    expect(install).not.toHaveBeenCalled();
    // files the host took in itself (a drop onto its window): its queue is cleared, not shown, and the same is said
    const queue = vi.fn<NonNullable<Harness["core"]["queue"]>>();
    h.core.queue = queue;
    act(() => {
      h.store.setState({ notice: null });
      host(QUEUED);
    });
    expect(queue).toHaveBeenCalledWith({ op: "clear" });
    expect(h.store.getState().content.open).toBe(false);
    expect(h.store.getState().notice?.text).toBe(`Not installed: nothing can be installed on the ${MODEL} yet`);
    expect(h.store.getState().notice?.text).toBe(`Not installed: nothing can be installed on the ${MODEL} yet`);

    // a way in: offered as on any other phone, and only what is still missing said
    act(() => {
      asEarly(h, { send_ways: ways, files: false });
    });
    expect(items()[0]).toEqual(["install", false, null]);
    expect(await screen.findByRole("button", { name: "Install content…" })).toBeTruthy();
    expect(screen.getByText(`ngfxe can't show the ${MODEL}'s content yet.`)).toBeTruthy();
  });

  it("exports its flash image as any phone's, from its row: the core sends its NAND beside it", async () => {
    const h = await started({ tickMs: 20 });
    const { library } = h.store.getState();
    const image = library?.images.find((i) => i.why == null);
    if (!library || !image) throw new Error("no image");
    renderIn(h, <App />);
    const exported = vi.spyOn(h.core, "exportImage");
    act(() => {
      const images = [{ ...image, product: PRODUCT, model: `${MODEL} (${PRODUCT})`, media: 8_000_000 }];
      h.store.setState({ library: { ...library, images } });
      h.store.getState().openModel(PRODUCT);
    });
    const save = await screen.findByRole("button", { name: /^Export flash image/ });
    expect(save).not.toHaveAttribute("aria-disabled");
    await userEvent.setup().click(save);
    // one command, the file named after the 6230 and its firmware; its NAND goes out beside it under the same name
    await waitFor(() => {
      expect(exported).toHaveBeenCalledTimes(1);
    });
    const [key, name, snapshot] = exported.mock.calls[0] ?? [];
    expect([key, snapshot]).toEqual([image.key, undefined]);
    expect(name).toMatch(new RegExp(`^${PRODUCT} .+\\.nor$`));
    expect(screen.getByText(/^Both of its flash memories/)).toBeInTheDocument();
  });

  it("exports a snapshot's flash image of one of its phones, from the snapshot's menu", async () => {
    const h = await started({ tickMs: 20 });
    const { library } = h.store.getState();
    const card = library?.phones.find((p) => p.key === "phone:everyday");
    if (!library || !card) throw new Error("no such phone");
    renderIn(h, <App />);
    const exported = vi.spyOn(h.core, "exportImage");
    act(() => {
      const phones = library.phones.map((p) =>
        p === card ? { ...p, product: PRODUCT, model: `${MODEL} (${PRODUCT})` } : p,
      );
      h.store.setState({ library: { ...library, phones } });
    });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: `Actions for ${card.name}` }));
    await user.click(await screen.findByRole("menuitem", { name: /Snapshots/ }));
    const sheet = await screen.findByRole("dialog", { name: `Snapshots of ${card.name}` });
    await user.click(await within(sheet).findByRole("button", { name: "Actions for Before the update" }));
    const item = await screen.findByRole("menuitem", { name: "Export flash image" });
    expect(item.getAttribute("aria-disabled") ?? item.getAttribute("data-disabled")).toBeNull();
    await user.click(item);
    await waitFor(() => {
      expect(exported).toHaveBeenCalledTimes(1);
    });
    const [key, name, snapshot] = exported.mock.calls[0] ?? [];
    expect([key, name]).toEqual([card.key, `${card.name} Before the update.nor`]);
    expect(snapshot).toEqual(expect.any(String));
  });

  it.each([
    [MODEL, PRODUCT, GALLERY],
    ["Nokia 9500 Communicator", "RA-2", SYSTEM],
  ])("says what the %s's last import kept: the NOR alone, or both flash memories", async (model, product, words) => {
    const h = await started({ tickMs: 20 });
    const { library } = h.store.getState();
    const image = library?.images.find((i) => i.why == null);
    if (!library || !image) throw new Error("no image");
    renderIn(h, <App />);
    const report = { images: 1, phones: 0, left_out: [], notes: [] };
    act(() => {
      const images = [{ ...image, product, model: `${model} (${product})` }];
      h.store.setState({ library: { ...library, images } });
      h.store.getState().openModel(product);
    });
    const line = () => document.querySelector("[data-upload-line]")?.textContent;
    // before any import: what an image of it is, both of its flash memories
    await waitFor(() => {
      expect(line()).toBe(words.both);
    });
    // the NOR alone: what is left out, and how to keep it
    act(() => {
      h.store.setState({ lastImport: { added: [image.key], report } });
    });
    expect(line()).toBe(words.one);
    // both files: its NAND kept with it
    act(() => {
      h.store.setState({ lastImport: { added: [image.key], report: { ...report, media: 1 } } });
    });
    expect(line()).toBe(words.both);
  });

  it("says in its image's row what the image holds, its size with its NAND's, the revision kept whole", async () => {
    const h = await started({ tickMs: 20 });
    const { library } = h.store.getState();
    const image = library?.images.find((i) => i.why == null);
    if (!library || !image) throw new Error("no image");
    renderIn(h, <App />);
    const nor = { ...image, product: PRODUCT, model: `${MODEL} (${PRODUCT})` };
    const nand = 8_000_000;
    const size = (i: Parameters<typeof imageSize>[1]) => formatSize(imageSize(h.store.getState(), i));
    act(() => {
      h.store.setState({ library: { ...library, images: [{ ...nor, media: nand }] } });
      h.store.getState().openModel(PRODUCT);
    });
    const facts = () => document.querySelector("[data-image-facts]");
    // both files: the two flash memories, the size both of them
    await waitFor(() => {
      expect(facts()?.textContent).toBe(`${image.revision} · NOR and NAND · ${size({ ...nor, media: nand })}`);
    });
    expect(facts()?.querySelector("[data-designator]")?.textContent).toBe(image.revision);
    // the NOR alone: said so, its own size
    act(() => {
      h.store.setState({ library: { ...library, images: [nor] } });
    });
    await waitFor(() => {
      expect(facts()?.textContent).toBe(`${image.revision} · NOR only · ${size(nor)}`);
    });
  });

  it("says a model of one flash memory is its whole flash in one file, with no NOR said of its image", async () => {
    // the families whose phones have their whole flash in the image (the 7610's die: its two NOR dies end to end)
    const whole = FAMILIES.filter((f) => f.nand === null).flatMap((f) => f.table.models);
    expect(whole.length).toBeGreaterThan(0);
    const h = await started({ tickMs: 20 });
    const { library } = h.store.getState();
    const image = library?.images.find((i) => i.why == null);
    if (!library || !image) throw new Error("no image");
    renderIn(h, <App />);
    for (const m of whole) {
      const one = { ...image, product: m.product, model: `${m.model} (${m.product})` };
      const own = imageSize(h.store.getState(), one);
      act(() => {
        h.store.setState({ library: { ...library, images: [one] } });
        h.store.getState().openModel(m.product);
      });
      await waitFor(() => {
        expect(document.querySelector("[data-upload-line]")?.textContent).toBe(
          "The phone's whole flash memory, in one file.",
        );
      });
      await waitFor(() => {
        expect(document.querySelector("[data-image-facts]")?.textContent).toBe(
          `${image.revision} · ${formatSize(own)}`,
        );
      });
    }
  });

  it("has Phone content greyed in its menu on Home, and said why", async () => {
    const h = await started({ tickMs: 20 });
    const { library } = h.store.getState();
    const card = library?.phones.find((p) => p.key === "phone:extra-keys");
    if (!library || !card) throw new Error("no such phone");
    renderIn(h, <App />);
    act(() => {
      const phones = library.phones.map((p) =>
        p === card ? { ...p, product: PRODUCT, model: `${MODEL} (${PRODUCT})` } : p,
      );
      h.store.setState({ library: { ...library, phones } });
    });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: `Actions for ${card.name}` }));
    const item = await screen.findByRole("menuitem", { name: /^Phone content…/ });
    expect(item.getAttribute("aria-disabled") ?? item.getAttribute("data-disabled")).not.toBeNull();
    expect(within(item).getByText(`Not on the ${MODEL} yet`)).toBeTruthy();
  });
});
