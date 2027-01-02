// SPDX-License-Identifier: MPL-2.0
// The browser's flash image builds: the client with a scripted factory worker against a scripted core on a
// MessageChannel: the capability announced, the page's files identified by the factory (never sent to the core), a
// build's progress and end as the core's `build` events, the image taken into storage by the core's `import` (the
// image, its stamp, its origin) with its report kept out of the page's stream, a missing file named (only one the
// factory's table does not mark optional: a model built from the installer alone builds without its product file, the
// image laid without one as `<build>-bare`), and Cancel ending the worker.

import { afterEach, describe, expect, it } from "vitest";

import { Client } from "../src/client.ts";
import { Factory, type FactoryIn, type FactoryOut, type FactoryWorker, type Medium } from "../src/factory/host.ts";
import {
  DEFAULT_OPTIONS,
  FAMILIES,
  PROTOCOL,
  WEB_DEFAULT_KEYS,
  familyOfBuild,
  familyOfProduct,
  withFamilies,
  type Endpoint,
} from "../src/index.ts";
import type { Event, Model, Support } from "../src/generated/protocol.ts";

interface Received {
  protocol: number;
  command: { type: string; [k: string]: unknown };
  files?: unknown[];
  req?: number;
}

/** A core on the other end of a channel: it records what came, and answers when told. */
class FakeCore {
  readonly channel = new MessageChannel();
  readonly got: Received[] = [];
  private waiters: (() => void)[] = [];

  constructor() {
    this.channel.port2.onmessage = (ev: MessageEvent) => {
      this.got.push(ev.data as Received);
      for (const w of this.waiters.splice(0)) w();
    };
  }

  get endpoint(): Endpoint {
    return this.channel.port1;
  }

  async next(type: string): Promise<Received> {
    for (;;) {
      const done = this.got.find((r) => r.command.type === type);
      if (done) {
        this.got.splice(this.got.indexOf(done), 1);
        return done;
      }
      await new Promise<void>((ok) => this.waiters.push(ok));
    }
  }

  send(event: Event): void {
    this.channel.port2.postMessage({ protocol: PROTOCOL, event });
  }

  /** An answer of the request `r` (its id beside the event, as the core sends it). */
  answer(r: Received, event: Event): void {
    this.channel.port2.postMessage({ protocol: PROTOCOL, event, req: r.req });
  }

  close(): void {
    this.channel.port1.close();
    this.channel.port2.close();
  }
}

/** A factory worker that answers as the module would: by the file's name -- a file identified as the protocol's
 *  `FirmwareFile`, its path and name the name given, its size its bytes', its kind with it --, and a build in two
 *  stages. */
class FakeWorker implements FactoryWorker {
  onmessage: ((ev: MessageEvent) => void) | null = null;
  readonly asked: FactoryIn[] = [];
  terminated = false;
  /** A build waits for this before its end (a test cancels meanwhile). */
  hold: Promise<void> = Promise.resolve();
  /** The other media a build returns beside its image, by their names beside it (the 6230's `final.nand`). */
  media: string[] = [];

  private answer(m: FactoryOut): void {
    setTimeout(() => this.onmessage?.({ data: m } as MessageEvent), 0);
  }

  postMessage(message: unknown): void {
    const m = message as FactoryIn;
    this.asked.push(m);
    if (m.type === "identify_folder") {
      // a folder given whole: one set, its members by their names
      this.answer({
        id: m.id,
        identified: {
          path: m.name,
          name: m.name,
          size: m.files.reduce((n, f) => n + f.file.size, 0),
          what: "a package's files",
          role: "flash_file",
          builds: ["ab12-0100"],
          kind: "flash_file",
          members: m.files.map((f) => ({
            kind: "main_image",
            name: f.name.split("/").pop() ?? f.name,
            builds: ["ab12-0100"],
          })),
        },
      });
      return;
    }
    if (m.type === "identify") {
      const pm = m.name.endsWith(".pm");
      const exe = m.name.endsWith(".exe");
      this.answer({
        id: m.id,
        identified: {
          path: m.name,
          name: m.name,
          size: m.file.size,
          what: pm ? "the AB-12 Phoenix product file" : exe ? "a data package installer (AB-12 MCU 01.00)" : "neither",
          role: pm ? "product_file" : exe ? "installer" : null,
          builds: pm || exe ? ["ab12-0100"] : [],
          kind: pm ? "product_file" : exe ? "installer" : "unknown",
        },
      });
      return;
    }
    if (m.type === "variants") {
      this.answer({ id: m.id, variants: { build: m.build, entries: [] } });
      return;
    }
    this.answer({ id: m.id, progress: { stage: "reading your package", done: 0, of: 4 } });
    // as the module lays it: without a product file among the files given, the build's die laid without one
    const die = m.files.some((f) => f.name.endsWith(".pm")) ? m.build : `${m.build}-bare`;
    void this.hold.then(() => {
      if (this.terminated) return;
      this.answer({ id: m.id, progress: { stage: "the image checked", done: 4, of: 4 } });
      this.answer({
        id: m.id,
        built: {
          die_rel: `${die}/r3/final.nor`,
          die: new Uint8Array([1, 2, 3]),
          stamp_rel: `${die}/r3/stamp.json`,
          stamp: new TextEncoder().encode("{}"),
          sha256: "0".repeat(64),
          reference: true,
          media: this.media.map((n): Medium => ({ rel: `${die}/r3/${n}`, bytes: new Uint8Array([4, 5]) })),
        },
      });
    });
  }

  terminate(): void {
    this.terminated = true;
  }
}

const MODEL: Model = {
  panels: [],
  options: [],
  defaults: DEFAULT_OPTIONS,
  sources: "memory",
  busy: false,
  machine_behaviour: 4,
  kept_behaviours: [],
  phones: [],
  images: [],
  used: 0,
};

/** The factory's table of one build, its product file optional or not. */
function table(optional: boolean): Support {
  return {
    models: [
      {
        product: "AB-12",
        model: "Demo Phone",
        skin: "",
        revisions: [{ board: "ab12-0100", name: "HWID 0100", title: "AB-12", runs: true, why: null }],
        builds: [
          {
            build: "ab12-0100",
            firmware: "V 01.00",
            boards: ["ab12-0100"],
            files: [
              { role: "installer", name: "ab12_100.exe", what: "the installer", format: "an installer" },
              {
                role: "product_file",
                name: "ab12.pm",
                what: "the product file",
                format: "a product file",
                ...(optional ? { optional: true } : {}),
              },
            ],
            die: "0".repeat(64),
            dies: [],
            dsp: ["hle", "lle"],
          },
        ],
      },
    ],
    forms: [{ id: "installer", taken: true, words: "", names: [], examples: [] }],
  };
}

const open: FakeCore[] = [];

async function started(optional = false): Promise<{ fake: FakeCore; core: Client; workers: FakeWorker[] }> {
  const fake = new FakeCore();
  open.push(fake);
  const workers: FakeWorker[] = [];
  const factory = new Factory(() => {
    const w = new FakeWorker();
    workers.push(w);
    return w;
  });
  const core = new Client({ store: "memory", links: "ws://h", macos: false }, fake.endpoint, null, factory);
  await fake.next("hello");
  fake.send({
    type: "ready",
    protocol: PROTOCOL,
    version: "test",
    storage: "memory",
    host: "a test",
    capabilities: ["premade"],
    unavailable: [],
  });
  fake.send({ type: "keys", ...WEB_DEFAULT_KEYS });
  fake.send({ type: "library", ...MODEL });
  await core.ready();
  await core.library();
  // the factory's table, as the page asks it at its start
  const t = core.firmware();
  await fake.next("firmware");
  fake.send({ type: "firmware", ...table(optional) });
  await t;
  return { fake, core, workers };
}

afterEach(() => {
  for (const f of open.splice(0)) f.close();
});

/** How a request ends: its rejection's words, or that it resolved or had not settled 50 ms on. */
function ending(p: Promise<unknown>): Promise<string> {
  return Promise.race([
    p.then(
      () => "resolved",
      (e: unknown) => (e instanceof Error ? e.message : String(e)),
    ),
    new Promise<string>((ok) => setTimeout(() => ok("not settled"), 50)),
  ]);
}

const PACKAGE = () => [
  new File([new Uint8Array([9])], "ab12_100.exe"),
  new File([new Uint8Array([8])], "ab12.pm"),
  new File(["x"], "notes.txt"),
];

/** A report of `images` flash images taken in, nothing left out. */
const taken = (images: number) => ({ images, phones: 0, left_out: [], notes: [] });

describe("the browser's firmware image builds", () => {
  it("say the page builds, and identify the page's files with the factory, not the core", async () => {
    const { fake, core, workers } = await started();
    expect((await core.ready()).capabilities).toEqual(["premade", "build_images"]);
    expect(workers).toHaveLength(0); // the factory's worker starts when a page first builds
    const files = await core.firmwareFiles(PACKAGE());
    expect(files.map((f) => [f.name, f.role, f.builds])).toEqual([
      ["ab12_100.exe", "installer", ["ab12-0100"]],
      ["ab12.pm", "product_file", ["ab12-0100"]],
      ["notes.txt", null, []],
    ]);
    expect(files[0]).toMatchObject({ path: "ab12_100.exe", size: 1 });
    expect(workers).toHaveLength(1);
    expect(fake.got.some((r) => r.command.type === "firmware_files")).toBe(false);
  });

  it("take each file as the factory's module identified it, its kind with it, as the desktop's core sends it", async () => {
    const { core } = await started();
    const folder = { file: new File([new Uint8Array([1])], "rm1.fls"), path: "pkg/rm1.fls" };
    const files = await core.firmwareFiles([...PACKAGE(), folder]);
    expect(files.map((f) => [f.name, f.kind])).toEqual([
      ["ab12_100.exe", "installer"],
      ["ab12.pm", "product_file"],
      ["notes.txt", "unknown"],
      ["pkg", "flash_file"],
    ]);
  });

  it("build an image: its stages told, the die taken in by the core's import, its key answered", async () => {
    const { fake, core } = await started();
    await core.firmwareFiles(PACKAGE());
    const seen: string[] = [];
    const reports: number[] = [];
    core.on("build", (e) => seen.push(e.progress.kind === "running" ? `running ${e.progress.done}` : e.progress.kind));
    core.on("import_report", (e) => reports.push(e.images));
    const done = core.buildImage("ab12-0100", ["ab12_100.exe", "ab12.pm"]);
    const imp = await fake.next("import");
    expect(imp.command).toEqual({
      type: "import",
      purpose: "images",
      paths: ["dies/ab12-0100/r3/final.nor", "dies/ab12-0100/r3/stamp.json", "dies/ab12-0100/r3/origin"],
    });
    expect(imp.files).toHaveLength(3);
    expect(new TextDecoder().decode(imp.files?.[2] as ArrayBuffer)).toBe("built\n");
    fake.answer(imp, { type: "import_report", ...taken(1) });
    await expect(done).resolves.toBe("dies/ab12-0100/r3/final.nor");
    expect(seen).toEqual(["running 0", "running 0", "running 4", "done"]);
    // the build's own import is not the page's
    expect(reports).toEqual([]);
    // the page's next import has its report
    const mine = core.import([{ file: new File(["y"], "a.nor"), path: "a.nor" }]);
    const page = await fake.next("import");
    fake.answer(page, { type: "import_report", ...taken(2) });
    await expect(mine).resolves.toMatchObject({ report: taken(2) });
  });

  it("takes an image's other media in beside it, and fails a build whose medium the storage left out", async () => {
    for (const left of [false, true]) {
      const { fake, core, workers } = await started();
      await core.firmwareFiles(PACKAGE());
      for (const w of workers) w.media = ["final.nand"];
      const done = core.buildImage("ab12-0100", ["ab12_100.exe", "ab12.pm"]);
      const imp = await fake.next("import");
      const at = "dies/ab12-0100/r3/final.nand";
      expect(imp.command).toMatchObject({
        paths: expect.arrayContaining(["dies/ab12-0100/r3/final.nor", at]) as unknown,
      });
      expect(imp.files).toHaveLength(4);
      const why = left ? [{ name: at, why: "the storage is full" }] : [];
      fake.answer(imp, { type: "import_report", ...taken(left ? 0 : 1), left_out: why });
      if (left) await expect(done).rejects.toThrow(`storage did not keep the image: ${at}: the storage is full`);
      else await expect(done).resolves.toBe("dies/ab12-0100/r3/final.nor");
    }
  });

  it("fails a build whose die the storage left out, saying why", async () => {
    const { fake, core } = await started();
    await core.firmwareFiles(PACKAGE());
    const done = core.buildImage("ab12-0100", ["ab12_100.exe", "ab12.pm"]);
    const imp = await fake.next("import");
    const die = "dies/ab12-0100/r3/final.nor";
    fake.answer(imp, { type: "import_report", ...taken(0), left_out: [{ name: die, why: "the storage is full" }] });
    await expect(done).rejects.toThrow(`storage did not keep the image: ${die}: the storage is full`);
  });

  it("names a missing file, and a cancel ends the worker", async () => {
    const { core, workers } = await started();
    await core.firmwareFiles(PACKAGE().slice(0, 1));
    const ends: string[] = [];
    core.on("build", (e) => {
      if (e.progress.kind === "failed") ends.push(e.progress.why);
      if (e.progress.kind === "cancelled") ends.push("cancelled");
    });
    await expect(core.buildImage("ab12-0100", ["ab12_100.exe"])).rejects.toThrow("missing: ab12.pm");
    await core.firmwareFiles(PACKAGE().slice(1, 2));
    const [w] = workers;
    if (!w) throw new Error("no worker");
    let release: () => void = () => undefined;
    w.hold = new Promise((ok) => {
      release = ok;
    });
    const building = core.buildImage("ab12-0100", ["ab12_100.exe", "ab12.pm"]);
    await new Promise((ok) => setTimeout(ok, 5));
    core.cancelBuild("ab12-0100");
    release();
    await expect(building).rejects.toMatchObject({ name: "AbortError" });
    expect(w.terminated).toBe(true);
    expect(ends).toEqual(["missing: ab12.pm", "cancelled"]);
    // the next request starts another worker
    await core.firmwareFiles(PACKAGE().slice(2));
    expect(workers).toHaveLength(2);
  });

  it("build from the installer alone where the table marks the product file optional: the die laid without one", async () => {
    const { fake, core, workers } = await started(true);
    await core.firmwareFiles(PACKAGE().slice(0, 1));
    const done = core.buildImage("ab12-0100", ["ab12_100.exe"]);
    const imp = await fake.next("import");
    // the worker was asked with the files given, whole: no product file among them
    const asked = workers[0]?.asked.find((m) => m.type === "build");
    expect(asked).toMatchObject({ type: "build", build: "ab12-0100" });
    expect(asked?.type === "build" ? asked.files.map((f) => f.name) : null).toEqual(["ab12_100.exe"]);
    expect(imp.command).toEqual({
      type: "import",
      purpose: "images",
      paths: ["dies/ab12-0100-bare/r3/final.nor", "dies/ab12-0100-bare/r3/stamp.json", "dies/ab12-0100-bare/r3/origin"],
    });
    fake.answer(imp, { type: "import_report", ...taken(1) });
    await expect(done).resolves.toBe("dies/ab12-0100-bare/r3/final.nor");
    // still the installer's to give
    await expect(core.buildImage("ab12-0100", [])).rejects.toThrow("missing: ab12_100.exe");
  });

  it("identify a folder given whole as one, and build from all its files", async () => {
    const { fake, core, workers } = await started(true);
    const folder = [
      { file: new File([new Uint8Array([1])], "ab1201.000"), path: "AB-12/ab1201.000" },
      { file: new File([new Uint8Array([2])], "ab12_01.00a"), path: "AB-12/ab12_01.00a" },
    ];
    const files = await core.firmwareFiles([...folder, new File([new Uint8Array([3])], "loose.bin")]);
    expect(files.map((f) => [f.name, f.role, f.size, f.members?.length ?? 0])).toEqual([
      ["AB-12", "flash_file", 2, 2],
      ["loose.bin", null, 1, 0],
    ]);
    expect(workers[0]?.asked.map((m) => m.type)).toEqual(["identify_folder", "identify"]);
    const done = core.buildImage("ab12-0100", ["AB-12"]);
    const imp = await fake.next("import");
    const asked = workers[0]?.asked.find((m) => m.type === "build");
    expect(asked?.type === "build" ? asked.files.map((f) => f.name) : null).toEqual([
      "AB-12/ab1201.000",
      "AB-12/ab12_01.00a",
    ]);
    expect(imp.command).toMatchObject({ type: "import", purpose: "images" });
    fake.answer(imp, { type: "import_report", ...taken(1) });
    await expect(done).resolves.toBe("dies/ab12-0100-bare/r3/final.nor");
  });

  it("build a build the table does not list only with both files, as it always was", async () => {
    const { core } = await started(true);
    await core.firmwareFiles(PACKAGE().slice(0, 1));
    await expect(core.buildImage("zz99-0100", ["ab12_100.exe"])).rejects.toThrow(
      "missing: the Phoenix product file (.pm)",
    );
  });

  it("build nothing once the core is gone: said at once, the factory not asked, never a wait without end", async () => {
    const { core, workers } = await started();
    await core.firmwareFiles(PACKAGE());
    const asked = workers[0]?.asked.length;
    core.dispose();
    expect(await ending(core.buildImage("ab12-0100", ["ab12_100.exe", "ab12.pm"]))).toBe("the core was ended");
    expect(workers[0]?.asked.length).toBe(asked);
  });

  it("end a build whose die the core gone can no longer take: in the core's words, its end told", async () => {
    const { fake, core, workers } = await started();
    await core.firmwareFiles(PACKAGE());
    const [w] = workers;
    if (!w) throw new Error("no worker");
    let release: () => void = () => undefined;
    w.hold = new Promise((ok) => {
      release = ok;
    });
    const ends: string[] = [];
    core.on("build", (e) => {
      if (e.progress.kind === "failed") ends.push(e.progress.why);
    });
    const dead = new Promise((ok) => core.on("dead", ok));
    const building = core.buildImage("ab12-0100", ["ab12_100.exe", "ab12.pm"]);
    await new Promise((ok) => setTimeout(ok, 5));
    fake.send({ type: "panic", message: "boom" });
    await dead;
    release();
    expect(await ending(building)).toBe("the core panicked: boom");
    expect(ends).toEqual(["the core panicked: boom"]);
  });
});

/** A family's factory worker: it knows the family's installer (a file named `rh12…`, of the first build of the
 *  family's table) and nothing of today's files. */
class FamilyWorker extends FakeWorker {
  override postMessage(message: unknown): void {
    const m = message as FactoryIn;
    if (m.type === "identify" && m.name.startsWith("rh12")) {
      this.asked.push(m);
      setTimeout(
        () =>
          this.onmessage?.({
            data: {
              id: m.id,
              identified: {
                path: m.name,
                name: m.name,
                size: m.file.size,
                what: "a data package installer (RH-12 MCU 05.50)",
                role: "installer",
                builds: [FAMILY_BUILD],
                kind: "installer",
              },
            },
          } as MessageEvent),
        0,
      );
      return;
    }
    super.postMessage(message);
  }
}

/** The family's first build, from its generated table. */
const FAMILY = FAMILIES[0];
const FAMILY_BUILD = FAMILY?.table.models[0]?.builds[0]?.build ?? "";
const FAMILY_PRODUCT = FAMILY?.table.models[0]?.product ?? "";

/** A client whose page offers `families`, its factory's workers by family (`""`: today's) as they were started. */
async function offering(
  families: string[],
): Promise<{ core: Client; by: Map<string, FakeWorker[]>; support: Support }> {
  const fake = new FakeCore();
  open.push(fake);
  const by = new Map<string, FakeWorker[]>();
  const keep = (f: string, w: FakeWorker) => {
    by.set(f, [...(by.get(f) ?? []), w]);
    return w;
  };
  const factory = new Factory(
    () => keep("", new FakeWorker()),
    (f) => keep(f, new FamilyWorker()),
  );
  const core = new Client({ store: "memory", links: "ws://h", macos: false, families }, fake.endpoint, null, factory);
  await fake.next("hello");
  fake.send({
    type: "ready",
    protocol: PROTOCOL,
    version: "test",
    storage: "memory",
    host: "a test",
    capabilities: [],
    unavailable: [],
  });
  fake.send({ type: "keys", ...WEB_DEFAULT_KEYS });
  fake.send({ type: "library", ...MODEL });
  await core.ready();
  const t = core.firmware();
  await fake.next("firmware");
  fake.send({ type: "firmware", ...table(false) });
  return { core, by, support: await t };
}

describe("a family whose modules the page loads only for it", () => {
  it("is in the generated table, and its builds and models are known as its own", () => {
    expect(FAMILY?.name).toBe("tiku");
    expect(FAMILY_BUILD).not.toBe("");
    expect(familyOfProduct(FAMILY_PRODUCT)).toBe(FAMILY?.name);
    expect(familyOfBuild(FAMILY_BUILD)).toBe(FAMILY?.name);
    expect(familyOfBuild(`${FAMILY_BUILD}-bare`)).toBe(FAMILY?.name);
    expect(familyOfBuild("ab12-0100")).toBeNull();
    expect(familyOfProduct("AB-12")).toBeNull();
  });

  it("is told by the start of a build's id, of every family's builds and of versions no build registers", () => {
    for (const f of FAMILIES) {
      for (const m of f.table.models) {
        const registered = m.builds.flatMap((b) => [b.build, ...b.dies.map((d) => d.id)]);
        expect(registered.length).toBeGreaterThan(0);
        for (const id of registered) expect(familyOfBuild(id), id).toBe(f.name);
      }
    }
    // the ids the factory gives an unregistered version, one of its variants and another image of a version
    expect(familyOfBuild("rm12-v4.01.0")).toBe("upp-omap1");
    expect(familyOfBuild("ra2-v4.51.1-0521328")).toBe("upp-omap1");
    expect(familyOfBuild("rh12-v0540")).toBe("tiku");
    expect(familyOfBuild("nhl10-v5.53.0-p01234567")).toBe("wd2");
    // today's own, a name that only begins alike, and none
    expect(familyOfBuild("rh20-v0515")).toBeNull();
    expect(familyOfBuild("rm120-v0100")).toBeNull();
    expect(familyOfBuild("")).toBeNull();
  });

  it("adds its models to a table that lacks them, once, in the factory's order", () => {
    const t = table(false);
    const added = withFamilies(t, [FAMILY?.name ?? ""]);
    expect(added.models.map((m) => m.product)).toContain(FAMILY_PRODUCT);
    expect(withFamilies(added, [FAMILY?.name ?? ""]).models).toHaveLength(added.models.length);
    expect(withFamilies(t, [])).toBe(t);
    const names = added.models.map((m) => m.model);
    expect(names).toEqual([...names].sort());
  });

  it("lists its models where the page offers it, and not otherwise", async () => {
    const on = await offering([FAMILY?.name ?? ""]);
    expect(on.support.models.map((m) => m.product)).toContain(FAMILY_PRODUCT);
    const off = await offering([]);
    expect(off.support.models.map((m) => m.product)).not.toContain(FAMILY_PRODUCT);
  });

  it("lists every model of every family where the page offers them all, and none where it offers none", async () => {
    const early = FAMILIES.flatMap((f) => f.table.models.map((m) => m.product));
    expect(early).toEqual(expect.arrayContaining(["RH-12", "NHL-10", "RH-51"]));
    const listed = async (offered: string[]) =>
      (await offering(offered)).support.models.map((m) => m.product).filter((p) => early.includes(p));
    expect((await listed(FAMILIES.map((f) => f.name))).sort()).toEqual([...early].sort());
    expect(await listed([])).toEqual([]);
  });

  it("identifies the files given on its model's page with its own factory, and builds its builds there", async () => {
    const { core, by } = await offering([FAMILY?.name ?? ""]);
    const files = await core.firmwareFiles([new File([new Uint8Array([7])], "rh12_550.exe")], FAMILY_PRODUCT);
    expect(files.map((f) => f.builds)).toEqual([[FAMILY_BUILD]]);
    expect(by.get("")).toBeUndefined();
    const key = core.buildImage(FAMILY_BUILD, ["rh12_550.exe"]);
    void key.catch(() => undefined);
    await new Promise((ok) => setTimeout(ok, 10));
    const family = by.get(FAMILY?.name ?? "") ?? [];
    expect(family).toHaveLength(1);
    expect(family[0]?.asked.map((m) => m.type)).toEqual(["identify", "build"]);
    expect(by.get("")).toBeUndefined();
  });

  it("lists the variants of a version no build registers with its own factory, and builds it there", async () => {
    const { core, by } = await offering([FAMILY?.name ?? ""]);
    const unlisted = `${FAMILY_BUILD.slice(0, FAMILY_BUILD.indexOf("-"))}-v0100`;
    const given = ["rh12_550.exe", "rh12.pm"];
    await core.firmwareFiles(
      given.map((n) => new File([new Uint8Array([7])], n)),
      FAMILY_PRODUCT,
    );
    expect((await core.firmwareVariants(unlisted, given)).build).toBe(unlisted);
    void core.buildImage(unlisted, given).catch(() => undefined);
    await new Promise((ok) => setTimeout(ok, 10));
    const asked = (by.get(FAMILY?.name ?? "") ?? []).flatMap((w) => w.asked);
    expect(asked.map((m) => m.type)).toEqual(["identify", "identify", "variants", "build"]);
    expect(by.get("")).toBeUndefined();
  });

  it("asks its factory of a file today's names no build of, and never where the page does not offer it", async () => {
    const on = await offering([FAMILY?.name ?? ""]);
    // a file today's factory takes for no build (not an installer it knows)
    const found = await on.core.firmwareFiles([new File([new Uint8Array([7])], "rh12_550.bin")]);
    expect(found.map((f) => f.builds)).toEqual([[FAMILY_BUILD]]);
    expect(on.by.get("")?.[0]?.asked.map((m) => m.type)).toEqual(["identify"]);
    expect(on.by.get(FAMILY?.name ?? "")?.[0]?.asked.map((m) => m.type)).toEqual(["identify"]);
    const off = await offering([]);
    const none = await off.core.firmwareFiles([new File([new Uint8Array([7])], "rh12_550.bin")], FAMILY_PRODUCT);
    expect(none.map((f) => f.builds)).toEqual([[]]);
    expect(off.by.get(FAMILY?.name ?? "")).toBeUndefined();
  });
});
