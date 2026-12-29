// SPDX-License-Identifier: MPL-2.0
// A family of models still being brought up, in the store over the demo core given the family's switch: its model's
// page switches the core to the family's module where the page offers it (never where it does not), the choice kept
// for the next load while the page or the library holds the family; not while a phone runs. The skin editor opening a
// package of the family's model switches it too, and its check waits for that module. A die of the family picked
// or dropped on Home (its two files, or a die cache's folder) loads the family's module before it is taken in: today's
// modules read none of its images.

import { describe, expect, it, vi } from "vitest";

import { FAMILIES } from "@ngfxe/core";

import { FAMILY_KEY } from "../core/family";
import { createMockCore } from "../core/mock";
import type { Core, CoreEventName, ImportFile, ImportReport, Library } from "../core/types";
import { planDrop } from "../model/input/dropRoute";
import { running, started, until, wait } from "../test/harness";
import { catalogRows } from "./premade";

const FAMILY = FAMILIES[0]?.name ?? "";
const PRODUCT = FAMILIES[0]?.table.models[0]?.product ?? "";
/** An import's report with nothing in it. */
const NOTHING: ImportReport = { images: 0, phones: 0, media: 0, notes: [], left_out: [] };
const BOARD = FAMILIES[0]?.table.models[0]?.revisions[0]?.board ?? "";

/** The demo core with a family switch: the families it offers, each switch it was asked for, and a listing it tells
 *  the page as a core tells it of a change. */
function withFamilies(offered: string[]): {
  core: Core;
  asked: (string | null)[];
  list: (lib: Library) => void;
} {
  const asked: (string | null)[] = [];
  const base = createMockCore({ tickMs: 20 });
  let family: string | null = null;
  const listeners: ((lib: Library) => void)[] = [];
  const on = base.on.bind(base) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
  const core: Core = Object.assign(Object.create(base) as Core, {
    family: () => family,
    families: () => offered,
    setFamily: (f: string | null) => {
      asked.push(f);
      family = f;
      return Promise.resolve();
    },
    on: ((event: CoreEventName, cb: (payload: unknown) => void) => {
      if (event === "library") listeners.push(cb);
      return on(event, cb);
    }) as Core["on"],
  });
  return {
    core,
    asked,
    list: (lib) => {
      for (const l of listeners) l(lib);
    },
  };
}

describe("a family of models still being brought up", () => {
  it("switches the core to its module on its model's page where the page offers it, and keeps the choice", async () => {
    const { core, asked } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().openModel(PRODUCT);
    await wait(20);
    expect(asked).toEqual([FAMILY]);
    expect(h.store.getState().family).toBe(FAMILY);
    expect(h.deps.stored.get(FAMILY_KEY)).toBe(FAMILY);
    // today's model's page asks no switch: the family's module runs every phone
    h.store.getState().openModel("RH-20");
    await wait(20);
    expect(asked).toEqual([FAMILY]);
  });

  it("says which phone it loads the module for: the page's, also where the family has more than one", async () => {
    for (const { name, table } of FAMILIES)
      for (const { product, model } of table.models) {
        const h = await started({ tickMs: 20 }, withFamilies([name]).core);
        const said: string[] = [];
        h.store.subscribe((s) => {
          if (s.message !== null) said.push(s.message.text);
        });
        h.store.getState().openModel(product);
        await wait(20);
        expect(said).toContain(`Loading the ${model}…`);
      }
  });

  it("takes back what today's core said of the family's phones, until its own core has listed them", async () => {
    const { core, list } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    const lib = h.store.getState().library;
    const one = lib?.phones[0];
    if (!lib || !one) throw new Error("the demo core lists a phone");
    const mine = { ...one, key: "phone:apart", product: PRODUCT, why: "not in this version" };
    const refresh = vi.spyOn(core, "refresh").mockResolvedValue(undefined);
    h.store.setState({ library: { ...lib, phones: [mine] } });
    await h.store.getState().setFamily(FAMILY);
    const card = () => h.store.getState().library?.phones.find((p) => p.key === mine.key);
    expect(card()?.why).toBeNull();
    // what the family's own core says stands
    list({ ...lib, phones: [{ ...mine, why: "its flash image is gone" }] });
    expect(card()?.why).toBe("its flash image is gone");
    refresh.mockRestore();
  });

  it("starts a phone just brought in as its own module lists it, not by what today's said of it", async () => {
    const { core } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    const lib = h.store.getState().library;
    const one = lib?.phones.find((p) => p.why === null);
    if (!lib || !one) throw new Error("the demo core lists a phone");
    const why = "has no identity block: not a DCT-4 MCU image, or an encrypted one";
    h.store.setState({
      library: {
        ...lib,
        phones: lib.phones.map((p) => (p.key === one.key ? { ...p, product: PRODUCT, why } : p)),
        panels: lib.panels.map(([key, p]) => [key, key === one.key ? { ...p, face: null, why } : p]),
      },
    });
    // the family's module is there, its first listing a moment later
    vi.spyOn(core, "refresh").mockResolvedValue(undefined);
    let answer = (): void => undefined;
    const listing = vi.spyOn(core, "library").mockReturnValue(
      new Promise((ok) => {
        answer = () => {
          ok(lib);
        };
      }),
    );
    await h.store.getState().setFamily(FAMILY);
    const said: string[] = [];
    h.store.subscribe((s) => {
      if (s.message?.error === true) said.push(s.message.text);
    });
    const start = h.store.getState().startPhone(one.key);
    await until(() => listing.mock.calls.length > 0);
    expect(h.store.getState().starting?.key).toBe(one.key);
    expect(h.store.getState().phone).toBeNull();
    answer();
    await start;
    await running(h);
    expect(said).toEqual([]);
  });

  it("asks the family's module for the firmware list where today's was ended before it answered", async () => {
    const { core } = withFamilies([FAMILY]);
    const list = core.firmware.bind(core);
    let ended: (() => void) | null = null;
    const set = core.setFamily?.bind(core);
    core.firmware = () =>
      new Promise((_, no) => {
        ended = () => {
          no(new Error("the core was ended"));
        };
      });
    core.setFamily = async (f) => {
      core.firmware = list;
      ended?.();
      await wait(5);
      await set?.(f);
    };
    const h = await started({ tickMs: 20 }, core);
    const said: string[] = [];
    h.store.subscribe((s) => {
      if (s.message?.error === true) said.push(s.message.text);
    });
    h.store.setState({ support: null });
    const asked = h.store.getState().loadSupport();
    h.store.getState().openModel(PRODUCT);
    await asked;
    expect(h.store.getState().support).not.toBeNull();
    expect(said).toEqual([]);
  });

  it("asks the family's module for the registry's offer its model's page asked today's for, which was ended", async () => {
    const { core } = withFamilies([FAMILY]);
    const offer = core.catalog;
    if (!offer) throw new Error("the demo core has no registry");
    let ended: (() => void) | null = null;
    let cut = 0;
    const set = core.setFamily?.bind(core);
    core.catalog = () =>
      new Promise((_, no) => {
        ended = () => {
          cut += 1;
          no(new Error("the core was ended"));
        };
      });
    // as the page's core does: the imports in flight answered first, then today's module ended and the family's begun
    core.setFamily = async (f) => {
      await wait(1);
      core.catalog = offer;
      ended?.();
      await wait(5);
      await set?.(f);
    };
    const h = await started({ tickMs: 20 }, core);
    const errors: string[] = [];
    h.store.subscribe((s) => {
      if (s.images.error !== null) errors.push(s.images.error);
    });
    h.store.getState().openModel(PRODUCT);
    await until(() => h.store.getState().family === FAMILY && h.store.getState().images.catalog !== null);
    expect(cut).toBe(1);
    expect(h.store.getState().images.shown).toBe(true);
    expect(errors).toEqual([]);
  });

  it("a download asked for while the family's module still reads the registry waits for its list", async () => {
    const { core } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().listImages();
    const offered = catalogRows(h.store.getState().images.catalog);
    const row = offered.find((r) => r.key === null && r.action !== "replace")?.id ?? "";
    const catalog = core.catalog?.bind(core);
    const fetchImage = core.fetchImage?.bind(core);
    if (!catalog || !fetchImage) throw new Error("the demo core has no registry");
    // the family's core knows no image until it has read the registry, as the real one's
    let answer = (): void => undefined;
    const read = new Promise<void>((ok) => {
      answer = ok;
    });
    let asked = false;
    let known = false;
    core.catalog = async (server) => {
      asked = true;
      await read;
      known = true;
      return catalog(server);
    };
    core.fetchImage = (id, replace) =>
      known ? fetchImage(id, replace) : Promise.reject(new Error(`\`${id}\` is not in the registry index`));
    h.store.getState().openModel(PRODUCT);
    await until(() => asked);
    const done = h.store.getState().fetchImage(row, false);
    await wait(60);
    expect(h.store.getState().images.transfers[row]).toMatchObject({ kind: "running", done: 0 });
    answer();
    await done;
    expect(h.store.getState().images.transfers[row]?.kind).toBe("done");
  });

  it("is switched to for a phone brought in, by the board it was made as, its model unknown to today's module", async () => {
    const { core, asked, list } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    const lib = h.store.getState().library;
    if (!lib) throw new Error("no library");
    // an exported phone imported: today's module identifies nothing of its memory, and names the board from its record
    const first = lib.phones[0];
    if (!first) throw new Error("no phone");
    const brought = {
      ...first,
      key: "phone:brought-in",
      name: "Brought in",
      model: "?",
      product: "",
      firmware: "?",
      board: BOARD,
      revision: BOARD,
      image: null,
      why: "its flash image cannot run: has no identity block: not a DCT-4 MCU image, or an encrypted one",
    };
    list({ ...lib, phones: [...lib.phones, brought] });
    await wait(20);
    expect(asked).toEqual([FAMILY]);
    expect(h.store.getState().family).toBe(FAMILY);
  });

  it("is never switched to where the page does not offer it", async () => {
    const { core, asked } = withFamilies([]);
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().openModel(PRODUCT);
    await wait(20);
    expect(asked).toEqual([]);
    expect(h.store.getState().family).toBeNull();
  });

  it("is not switched to while a phone runs", async () => {
    const { core, asked } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().powerOn();
    await running(h);
    await h.store.getState().setFamily(FAMILY);
    expect(asked).toEqual([]);
    expect(h.store.getState().notice?.text ?? h.store.getState().message?.text).toBe("Stop the phone first");
  });

  it("is switched to as the skin editor opens a package of its model, the editor's check asked of its module", async () => {
    const { core, asked } = withFamilies([FAMILY]);
    // the family's module comes up a moment after it is asked for; each check names the module that answered it
    const set = core.setFamily?.bind(core);
    core.setFamily = async (f) => {
      await wait(30);
      await set?.(f);
    };
    const checked: (string | null)[] = [];
    const check = core.skinCheck.bind(core);
    core.skinCheck = (manifest, board) => {
      checked.push(core.family?.() ?? null);
      return check(manifest, board);
    };
    const h = await started({ tickMs: 20 }, core);
    const pkg = (id: string, fits: string[]) => ({
      id,
      title: id,
      built_in: true,
      skins: [],
      fits,
      findings: [],
      files: [],
    });
    h.store.setState({
      skins: { packages: [pkg("today", ["RH-20"]), pkg("early", [PRODUCT])], drafts: [], used: 0, notices: [] },
    });
    // today's model's package: no switch
    h.store.getState().editSkin("today", "library");
    await wait(20);
    expect(asked).toEqual([]);
    h.store.getState().closeSkinEditor();
    // the family's: its module first, and the check waits for it
    h.store.getState().editSkin("early", "library");
    await h.store.getState().checkSkin("{}");
    expect(asked).toEqual([FAMILY]);
    expect(checked).toEqual([FAMILY]);
    expect(h.store.getState().family).toBe(FAMILY);
  });

  it("is not switched to for the skin editor where the page does not offer it", async () => {
    const { core, asked } = withFamilies([]);
    const h = await started({ tickMs: 20 }, core);
    h.store.setState({
      skins: {
        packages: [
          { id: "early", title: "early", built_in: true, skins: [], fits: [PRODUCT], findings: [], files: [] },
        ],
        drafts: [],
        used: 0,
        notices: [],
      },
    });
    h.store.getState().editSkin("early", "library");
    await wait(20);
    expect(asked).toEqual([]);
    expect(h.store.getState().family).toBeNull();
  });
});

/** A die's two files as the factory leaves them, synthetic (no firmware): the NOR with the TIKU header's two marks
 *  (`7E AD 1B B6` at `+0x100`, `KaeP` at `+0x128`), the NAND erased; each at `dir` (none: picked as files). */
function die(dir = ""): ImportFile[] {
  const nor = new Uint8Array(0x4000).fill(0xff);
  nor.set([0x7e, 0xad, 0x1b, 0xb6], 0x100);
  nor.set(
    Array.from("KaeP", (c) => c.charCodeAt(0)),
    0x128,
  );
  const nand = new Uint8Array(0x4000).fill(0xff);
  return [
    { path: `${dir}final.nor`, file: new File([nor], "final.nor") },
    { path: `${dir}final.nand`, file: new File([nand], "final.nand") },
  ];
}

/** The demo core with a family switch, each switch and each import of images it was asked for in their order. */
function asked(offered: string[]): { core: Core; order: string[] } {
  const { core } = withFamilies(offered);
  const order: string[] = [];
  const set = core.setFamily?.bind(core);
  core.setFamily = async (f) => {
    order.push(`module ${f ?? "today's"}`);
    await set?.(f);
  };
  core.importFiles = (files, purpose) => {
    order.push(`${purpose}: ${files.map((f) => f.path).join(", ")}`);
  };
  return { core, order };
}

/** The 9500's two files, synthetic: its NOR is a modem's, with no marks at its head, and its disk. */
function modem(): ImportFile[] {
  const erased = () => new Uint8Array(0x4000).fill(0xff);
  return [
    { path: "final.nor", file: new File([erased()], "final.nor") },
    { path: "final.nand", file: new File([erased()], "final.nand") },
  ];
}

/** What a core reports of an import that left out `modem()`'s two files, the image as one of `family` (null: named by
 *  none). */
function leftOut(family: string | null): ImportReport {
  const why = "This is another phone's flash image.";
  return {
    ...NOTHING,
    left_out: [
      { name: "final.nor", why, ...(family === null ? {} : { family }) },
      { name: "final.nand", why },
    ],
  };
}

describe("an image without marks that the core names the family of", () => {
  /** The demo core offering `offered`, which answers each import of images with `answers`' next report. */
  function answering(offered: string[], answers: ImportReport[]): { core: Core; order: string[]; reports: number } {
    const { core, order } = asked(offered);
    const told: ((r: ImportReport) => void)[] = [];
    const seen = { core, order, reports: 0 };
    const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
    core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
      if (event === "report") told.push(cb);
      return on(event, cb);
    }) as Core["on"];
    const take = core.importFiles.bind(core);
    core.importFiles = (files, purpose) => {
      take(files, purpose);
      const report = answers.shift();
      if (report === undefined) return;
      seen.reports += 1;
      for (const cb of told) cb(report);
    };
    return seen;
  }

  it("is taken in by that family's module, with the file beside it", async () => {
    const { core, order } = answering([FAMILY], [leftOut(FAMILY), { ...NOTHING, images: 1, media: 1 }]);
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().importFiles(modem(), "images");
    await until(() => h.store.getState().lastImport !== null);
    expect(order).toEqual(["images: final.nor, final.nand", `module ${FAMILY}`, "images: final.nor, final.nand"]);
    // the first module's words are not shown: the second took them in
    expect(h.store.getState().lastImport?.report).toMatchObject({ images: 1, media: 1, left_out: [] });
    expect(h.store.getState().scanning).toBe(false);
  });

  it("is tried there once: what that module leaves out is said", async () => {
    const seen = answering([FAMILY], [leftOut(FAMILY), leftOut(FAMILY)]);
    const h = await started({ tickMs: 20 }, seen.core);
    h.store.getState().importFiles(modem(), "images");
    await until(() => h.store.getState().lastImport !== null);
    await wait(20);
    expect(seen.reports).toBe(2);
    expect(h.store.getState().lastImport?.report.left_out.map((l) => l.name)).toEqual(["final.nor", "final.nand"]);
  });

  it("is left out with the core's words where the page does not offer the family, or none is named", async () => {
    for (const [offered, family] of [
      [[], FAMILY],
      [["another"], FAMILY],
      [[FAMILY], null],
    ] as const) {
      const { core, order } = answering([...offered], [leftOut(family)]);
      const h = await started({ tickMs: 20 }, core);
      h.store.getState().importFiles(modem(), "images");
      await until(() => h.store.getState().lastImport !== null);
      expect(order).toEqual(["images: final.nor, final.nand"]);
      expect(h.store.getState().lastImport?.report.left_out).toHaveLength(2);
    }
  });

  it("is not taken in while a phone runs, and says why on the phone's hint line", async () => {
    const { core, order } = answering([FAMILY], [leftOut(FAMILY)]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().powerOn();
    await running(h);
    h.store.getState().importFiles(modem(), "images");
    await until(() => h.store.getState().notice?.error === true);
    expect(h.store.getState().notice?.text).toBe("Stop the phone first to add the Nokia 6230's flash image");
    expect(order).toEqual(["images: final.nor, final.nand"]);
    expect(h.store.getState().scanning).toBe(false);
  });
});

describe("a die of a family apart picked or dropped on Home", () => {
  it("picked as its two files, the NOR and the NAND, loads the family's module and is then taken in", async () => {
    const { core, order } = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().importFiles(die(), "images");
    await until(() => order.length === 2);
    expect(order).toEqual([`module ${FAMILY}`, "images: final.nor, final.nand"]);
    expect(h.store.getState().family).toBe(FAMILY);
  });

  it("picked as a die cache's folder, loads the family's module and is then taken in whole", async () => {
    const { core, order } = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    const dir = "rh12-v0550/r3/";
    const stamp = { path: `${dir}stamp.json`, file: new File(['{"build":"rh12-v0550"}'], "stamp.json") };
    const log = { path: `${dir}factory.log`, file: new File(["made"], "factory.log") };
    // as the folder picker hands them: the browser's order, the NOR not first
    h.store.getState().importFiles([log, ...die(dir).reverse(), stamp], "images");
    await until(() => order.length === 2);
    expect(order).toEqual([
      `module ${FAMILY}`,
      `images: ${dir}factory.log, ${dir}final.nand, ${dir}final.nor, ${dir}stamp.json`,
    ]);
  });

  it("dropped, goes to the phones by the same way", async () => {
    const { core, order } = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    const plan = await planDrop([], die());
    expect(plan.content).toEqual([]);
    h.store.getState().dropFiles(plan);
    await until(() => order.length === 2);
    expect(order).toEqual([`module ${FAMILY}`, "images: final.nor, final.nand"]);
  });

  it("is taken in at once where the page runs the family's module already", async () => {
    const { core, order } = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().setFamily(FAMILY);
    order.length = 0;
    h.store.getState().importFiles(die(), "images");
    await until(() => order.length === 1);
    expect(order).toEqual(["images: final.nor, final.nand"]);
  });

  it("leaves today's images to today's modules, and asks nothing where the page offers no family", async () => {
    const today = { path: "mine.nor", file: new File([new Uint8Array(0x4000).fill(0xff)], "mine.nor") };
    const offered = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, offered.core);
    h.store.getState().importFiles([today], "images");
    await until(() => offered.order.length === 1);
    expect(offered.order).toEqual(["images: mine.nor"]);
    const none = asked([]);
    const g = await started({ tickMs: 20 }, none.core);
    g.store.getState().importFiles(die(), "images");
    expect(none.order).toEqual(["images: final.nor, final.nand"]);
  });

  it("is not taken in while a phone runs, and says why on the phone's hint line", async () => {
    const { core, order } = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().powerOn();
    await running(h);
    h.store.getState().importFiles(die(), "images");
    await until(() => h.store.getState().notice?.error === true);
    expect(h.store.getState().notice?.text).toBe("Stop the phone first to add the Nokia 6230's flash image");
    expect(order).toEqual([]);
    expect(h.store.getState().scanning).toBe(false);
  });

  it("dropped on a running phone, says why in place of its drop's words", async () => {
    const { core, order } = asked([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().powerOn();
    await running(h);
    h.store.getState().dropFiles(await planDrop([], die()));
    await until(() => h.store.getState().notice?.error === true);
    expect(h.store.getState().notice?.text).toBe("Stop the phone first to add the Nokia 6230's flash image");
    expect(order).toEqual([]);
  });
});
