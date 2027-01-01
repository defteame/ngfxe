// SPDX-License-Identifier: MPL-2.0
// Where flash images are built (`build_images`), as the client asks: by the core's host through the core's commands
// (`CoreBuilds`), or in this page by the factory's own worker (./host.ts) where the host builds none itself (the
// browser: `PageBuilds`). A page build identifies the page's files with the factory's module and keeps them by name,
// waits for the files the factory's table does not mark optional, takes the built image into the core's storage as a
// dropped die cache is taken (the core's `import`), and reports its progress and end as the core's `build` events.
// Files given as the host's paths are still the core's to identify. A family whose modules a page loads only for it
// (../families.ts) is built by its own factory's worker: its builds by their id, files given for one of its models by
// the model the page names, and files today's factory names no build of by each family the page offers in turn.

import type { CoreEventName, CoreEvents, FirmwareVariantsEvent, ImportFile } from "../api.ts";
import { abortError } from "../answers.ts";
import { importFiles } from "../files.ts";
import type { BuildProgress, Capability, Command, FirmwareFile, ImportReport, Support } from "../generated/protocol.ts";
import type { Built, Factory, Given } from "./host.ts";
import { familyOfBuild, familyOfProduct } from "../families.ts";
import { asError } from "@ngfxe/host-web/text";

/** Flash image builds (module head): what `NgfxeCore`'s `firmwareFiles`, `firmwareVariants`, `buildImage` and
 *  `cancelBuild` do. */
export interface Builds {
  /** The capability this side adds to its host's (`ready.capabilities`): `build_images` where the page builds; none
   *  where the host builds itself or builds nothing. */
  readonly adds: Capability | null;
  /** Files offered for a build, identified: the page's files, or the host's paths; `product`: the model the page offers
   *  them for, where it names one. */
  files(files: readonly (File | ImportFile | string)[], product?: string): Promise<FirmwareFile[]>;
  /** The variants a build of files identified before offers. */
  variants(build: string, paths: readonly string[]): Promise<FirmwareVariantsEvent>;
  /** A flash image built from files identified before: its key, or why not. */
  build(build: string, paths: readonly string[], variant?: string): Promise<string>;
  /** Cancels a build. */
  cancel(build: string): void;
  /** Files identified before are shown for a build no more: copies a host made of them go. */
  letGo(paths: readonly string[]): void;
  /** The factory's table as the core last sent it (`firmware`): what a build waits for. */
  table(t: Support): void;
}

/** The client's requests, as `CoreBuilds` asks the core through them. */
export interface CoreRequests {
  /** A command to the core, its files alongside. */
  send(command: Command, beside?: { files?: unknown[] }): void;
  /** Calls `f` with every event named `type`; returns its removal. */
  on<K extends CoreEventName>(type: K, f: (e: CoreEvents[K]) => void): () => void;
  /** The next event named `type` that `pick` accepts; rejects when the core is gone. */
  next<K extends CoreEventName>(type: K, pick?: (e: CoreEvents[K]) => boolean): Promise<CoreEvents[K]>;
  /** A request's answer, settled by the listeners `listen` subscribes; rejects when the core is gone. */
  race<T>(listen: (ok: (v: T) => void, fail: (e: Error) => void) => (() => void)[]): Promise<T>;
}

/** The core's host builds (the desktop), or reports that it builds none: each request a command, each answer an
 *  event. */
export class CoreBuilds implements Builds {
  readonly adds = null;
  private readonly core: CoreRequests;

  constructor(core: CoreRequests) {
    this.core = core;
  }

  files(list: readonly (File | ImportFile | string)[], _product?: string): Promise<FirmwareFile[]> {
    const pageFiles = list.filter((f): f is File | ImportFile => typeof f !== "string");
    const p = this.core.next("firmware_files").then((e) => e.files);
    const paths = list.map((f) => (typeof f === "string" ? f : (importFiles([f])[0]?.path ?? "")));
    this.core.send(
      { type: "firmware_files", paths },
      pageFiles.length > 0 ? { files: importFiles(pageFiles).map((f) => f.file) } : {},
    );
    return p;
  }

  variants(build: string, paths: readonly string[]): Promise<FirmwareVariantsEvent> {
    const p = this.core.next("firmware_variants", (e) => e.build === build);
    this.core.send({ type: "firmware_variants", build, paths: [...paths] });
    return p;
  }

  build(build: string, paths: readonly string[], variant?: string): Promise<string> {
    const p = this.core.race<string>((ok, fail) => [
      this.core.on("build", (e) => {
        if (e.build !== build) return;
        const g = e.progress;
        if (g.kind === "running") return;
        if (g.kind === "done") ok(g.key);
        else if (g.kind === "failed") fail(new Error(g.why));
        else fail(abortError(`${build}: the build was cancelled`));
      }),
    ]);
    this.core.send({ type: "build_image", build, paths: [...paths], ...(variant === undefined ? {} : { variant }) });
    return p;
  }

  cancel(build: string): void {
    this.core.send({ type: "cancel_build", build });
  }

  letGo(paths: readonly string[]): void {
    this.core.send({ type: "let_go_firmware", paths: [...paths] });
  }

  table(): void {
    // the host keeps its own table
  }
}

/** What the page's builds take of the client they serve. */
export interface PageHost {
  /** The factory's table, asked of the core (the client's `firmware()`, which also passes it here: `table`). */
  firmware(): Promise<Support>;
  /** Takes files into the core's storage by its `import`, answered by request id: the import's report, kept from the
   *  page's listeners; a failure the core answers comes back as the first path left out; rejects when the core is
   *  gone. */
  store(paths: string[], files: ArrayBuffer[]): Promise<ImportReport>;
  /** Reports a build's progress or end as the core's `build` event. */
  tell(build: string, progress: BuildProgress): void;
}

/** The page builds (module head): the factory's worker for the page's files, the core for the host's paths
 *  (`core`). */
export class PageBuilds implements Builds {
  readonly adds = "build_images";
  private readonly factory: Factory;
  private readonly host: PageHost;
  private readonly core: Builds;
  /** The files offered for a build and identified here, by name (`files`): a file, or a folder's files by their paths
   *  under its name. */
  private readonly offered = new Map<string, Given[]>();
  /** The factory's table as the core last sent it (`table`): what a build here waits for. */
  private known: Support | null = null;
  /** Rows for versions no build registers, as the files identified here named them (a file's `unlisted`), by build:
   *  what such a build waits for. */
  private readonly unlisted = new Map<string, Support["models"][number]["builds"][number]>();

  /** The families the page offers (../families.ts), whose builds their own factory's worker makes. */
  private readonly families: readonly string[];

  constructor(factory: Factory, host: PageHost, core: Builds, families: readonly string[] = []) {
    this.factory = factory;
    this.host = host;
    this.core = core;
    this.families = families.filter((f) => factory.builds(f));
  }

  /** The family whose factory makes `build` (`""`: today's). */
  private familyOf(build: string): string {
    const f = familyOfBuild(build);
    return f !== null && this.families.includes(f) ? f : "";
  }

  files(list: readonly (File | ImportFile | string)[], product?: string): Promise<FirmwareFile[]> {
    // the page's own files: identified by the factory's module (the family's, for a model of a family offered); a
    // host's paths are the core's
    const pageFiles = list.filter((f): f is File | ImportFile => typeof f !== "string");
    const named = product === undefined ? null : familyOfProduct(product);
    const family = named !== null && this.families.includes(named) ? named : "";
    return pageFiles.length === list.length ? this.identify(importFiles(pageFiles), family) : this.core.files(list);
  }

  /** Identifies files with the factory's module (`family`'s: `""`, today's) in the order given, a picked or dropped
   *  folder (the files whose paths name it) as one set, and keeps them by name for a build. A file today's factory
   *  names no build of is asked of each family offered in turn, and the first that names one answers. */
  private async identify(files: ImportFile[], family: string): Promise<FirmwareFile[]> {
    // the files given loose, and each folder's, in the order first met
    const groups = new Map<string, Given[]>();
    for (const f of files) {
      const slash = f.path.indexOf("/");
      const key = slash > 0 ? f.path.slice(0, slash) : f.path;
      const given = groups.get(key) ?? [];
      given.push({ name: f.path, file: f.file });
      groups.set(key, given);
    }
    const out: FirmwareFile[] = [];
    for (const [name, given] of groups) {
      const folder = given.length > 1 || given.some((g) => g.name !== name);
      const first = given[0];
      if (!first) continue;
      const ask = (f: string) =>
        folder ? this.factory.identifyFolder(name, given, f) : this.factory.identify(new File([first.file], name), f);
      let x = await ask(family);
      if (family === "" && namesNone(x)) {
        for (const f of this.families) {
          const y = await ask(f);
          if (!namesNone(y)) {
            x = y;
            break;
          }
        }
      }
      this.offered.set(name, given);
      for (const b of (x.unlisted ?? []).flatMap((m) => m.builds)) this.unlisted.set(b.build, b);
      // the module's answer as is: the same mapping the desktop's core sends, with its kind
      out.push(x);
    }
    return out;
  }

  variants(build: string, paths: readonly string[]): Promise<FirmwareVariantsEvent> {
    const given = paths.flatMap((p) => this.offered.get(p) ?? []);
    return this.factory.variants(build, given, this.familyOf(build)).then((v) => ({ type: "firmware_variants", ...v }));
  }

  /** A build in the page: the factory's module makes the image from **the files given, passed whole** (the installer,
   *  or the package's flash files loose or in a folder, and the product file when given). The build waits only for the
   *  files the factory's table does not mark optional (`missingFor`: a model built without a product file needs none).
   *  The core's storage takes the result as a dropped die cache (its `import`: the image, its stamp, its `origin`, and
   *  its other media beside it: the 6230's NAND), and the image's key is returned; progress and end go out as the
   *  core's `build` events. */
  async build(build: string, paths: readonly string[], variant?: string): Promise<string> {
    const tell = (progress: BuildProgress) => {
      this.host.tell(build, progress);
    };
    const given = paths.flatMap((p) => this.offered.get(p) ?? []);
    const isPm = (g: Given) => g.name.toLowerCase().endsWith(".pm");
    const pm = given.some(isPm);
    const pack = given.some((g) => !isPm(g));
    const missing = await this.missingFor(build, pack, pm);
    if (!pack || missing.length > 0) {
      const why = `missing: ${missing.join("; ")}`;
      tell({ kind: "failed", why });
      throw new Error(why);
    }
    tell({ kind: "running", stage: "starting", done: 0, of: 4 });
    let built: Built;
    try {
      built = await this.factory.build(
        build,
        given,
        (s) => {
          tell({ kind: "running", ...s });
        },
        variant,
        this.familyOf(build),
      );
    } catch (e) {
      const err = asError(e);
      tell(err.name === "AbortError" ? { kind: "cancelled" } : { kind: "failed", why: err.message });
      throw err;
    }
    const dir = built.die_rel.slice(0, built.die_rel.lastIndexOf("/"));
    const key = `dies/${built.die_rel}`;
    let report: ImportReport;
    const media = built.media ?? [];
    const kept = [key, ...media.map((m) => `dies/${m.rel}`)];
    try {
      report = await this.host.store(
        [key, `dies/${built.stamp_rel}`, `dies/${dir}/origin`, ...kept.slice(1)],
        [
          built.die.slice().buffer,
          built.stamp.slice().buffer,
          new TextEncoder().encode("built\n").buffer,
          ...media.map((m) => m.bytes.slice().buffer),
        ],
      );
    } catch (e) {
      // the core is gone: nothing kept, reported in its words
      const err = asError(e);
      tell({ kind: "failed", why: err.message });
      throw err;
    }
    // the image whole, its other media with it
    const refused = report.left_out.filter((l) => kept.includes(l.name));
    if (refused.length > 0) {
      const why = `storage did not keep the image: ${refused.map((l) => `${l.name}: ${l.why}`).join("; ")}`;
      tell({ kind: "failed", why });
      throw new Error(why);
    }
    tell({ kind: "done", key, reference: built.reference, ...(built.asks === true ? { asks: true } : {}) });
    return key;
  }

  /** The files of `build`'s row in the factory's table that a build waits for (those not marked optional) and was not
   *  given, by name, a second installer and another phone's package left to the factory (it says which one is not here,
   *  where the build wanted needs it); for a version no build registers, the row its file brought; for a build in
   *  neither, the installer and the product file. */
  private async missingFor(build: string, installer: boolean, pm: boolean): Promise<string[]> {
    const t = this.known ?? (await this.host.firmware().catch(() => null));
    const row = t?.models.flatMap((m) => m.builds).find((b) => b.build === build) ?? this.unlisted.get(build);
    if (!row) {
      return [installer ? null : "the data package installer", pm ? null : "the Phoenix product file (.pm)"].filter(
        (x) => x !== null,
      );
    }
    return row.files
      .filter(
        (f) =>
          f.optional !== true &&
          f.role !== "variant_installer" &&
          f.role !== "loader_package" &&
          !(f.role === "installer" ? installer : pm),
      )
      .map((f) => f.name);
  }

  cancel(): void {
    this.factory.cancel();
  }

  letGo(): void {
    // the page's own files: read where they lie, never copied
  }

  table(t: Support): void {
    this.known = t;
  }
}

/** Whether an identified file names no build: none of its own, no version no build registers, no member's. */
function namesNone(x: FirmwareFile): boolean {
  return (
    x.builds.length === 0 && (x.unlisted ?? []).length === 0 && (x.members ?? []).every((m) => m.builds.length === 0)
  );
}
