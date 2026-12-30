// SPDX-License-Identifier: MPL-2.0
// The pre-built images in the core's worker: the protocol's `catalog`, `fetch_image` and `cancel_image` are answered
// here, beside the core's module, which starts behind this layer and never sees them. Fetching, hashing and unpacking
// an image is host plumbing, which on the web is the worker's script (the module's size budget is the machine's).
//
// - **The offer**: the manifest fetched and read by ./rules.ts (the twin of ngfxe-images, held to it by the cases
//   `cargo xtask gen ts` writes), each image's die hashed by the core (`hash`: exactly what storage holds), and the
//   rows projected into the protocol's `ImageOffer`.
// - **A download** goes into `dies/.partial/<id>.nor.gz.part` (./partials.ts: the origin-private file system through a
//   synchronous handle, else memory) and resumes with `Range: bytes=N-`: a `206` is taken only when its
//   `Content-Range` starts at N (from a server on another origin that does not expose it, when its length is what is
//   missing), a `200` from the start, and a `416` or a wrong start begins again; three attempts, as natively. An answer
//   that sends nothing for the stall's time (no headers, or no new byte: ../worker/stall.ts) is aborted and asked again
//   from where its part stopped, within those attempts; the manifest and stamps, small files, are asked once more
//   after a stall and fail after a second. Progress is posted at most every 256 KiB; a cancel stops the download
//   between two chunks and leaves the part.
// - **Checked before anything is installed**: the member's size and SHA-256, the die inflated by the browser's
//   `DecompressionStream` and its size and SHA-256, and the factory stamp's size, SHA-256 and facts. A file that fails
//   its check is deleted, never resumed. Then the die and its stamp are installed through the core's own `import`, as a
//   dropped die cache is (`dies/<build>/r<N>/final.nor`, `stamp.json`: `Place::Die`; the core lists the library again),
//   the stored die is hashed by the core once more, and the part is removed.
// - **Never held whole**: a phone's flash memories are tens of megabytes each, and a phone's browser has little memory.
//   A member is inflated from its part into a file of the core's temporaries a piece at a time (./partials.ts), the core
//   hashes both by their paths, and its `import` is given that file, which it copies a block at a time.
// - **An image of a lay of its own** (`flash-image/2`, with a NAND beside its NOR where it has one): offered where the
//   `catalog` command carries the lays the page runs (`lays`, the client's), and judged by its lay's own pair. Its
//   members come down in turn, each into a part of its own, their progress one download's; every one is checked before
//   any is imported, the other media first and the stamp last. It goes to the factory's own folder: another die there is
//   the person's, and is replaced only when asked; the image's own NOR with its NAND missing or wrong is half an
//   install, and comes again. Only the module of such a phone's family keeps the other media (`ImagesEnv.media`):
//   another refuses the download of one that has them first.
// - **A store that does not let the page read it**: a browser reports only that a fetch failed when a server on
//   another origin does not answer the page's origin with CORS (a registry on another origin, or the store a registry
//   redirects a download to: a `302` to a presigned URL). A registry on another origin then gets a message saying what
//   it must send, and is retried like any failure (it may also be down). A download from this origin is asked again
//   without following redirects, and a redirect is reported (the store did not let the page read it) and not retried,
//   since a CORS refusal does not mend itself; anything else is a network failure and is retried. A cross-origin
//   isolated page (COEP `require-corp`) needs nothing more of a store than CORS: a CORS fetch is not subject to
//   `Cross-Origin-Resource-Policy`.
// - **With the site's cookies**: a `catalog` command carrying `credentials: "include"` (the client's, for the registry
//   its page's environment names: behind the site's access code, on another origin of the same site) is fetched with
//   them: the manifest, then each download of that offer, its ranges and stamp alike. Any other uses the browser's
//   default (`same-origin`). Every request stays simple (a `GET`, and a single `Range: bytes=N-`, which the Fetch
//   standard lets through without a preflight), so a server answers CORS on the request itself; with cookies it names
//   the page's origin (never `*`) and allows credentials.
//
// Every `catalog` event answers a `catalog` command (a page that wants a row's state after a download asks again). The
// layer asks the core only after its `ready` (the page's `hello` opened storage). The core answers `hash` and `import`
// in the order asked, the page's and the layer's alike: the layer keeps that order and takes its own answers out of the
// page's stream.

import type {
  ImageOffer,
  ImageOfferAction,
  ImageOfferRegistry,
  Event,
  ImageTransfer,
  ImportReport,
} from "../generated/protocol.ts";
import { LAYER_REQS, PROTOCOL } from "../generated/protocol.ts";
import { type CoreModule, type Port, commandOf, interpose } from "../worker/layer.ts";
import { STALL_MS, Stalled, bodyWithin, readWithin, stallWords, stalledTwice, within } from "../worker/stall.ts";
import { noneTakenIn, reportOf } from "../report.ts";
import { type PartialFile, type Partials, partials as defaultPartials, temporary } from "./partials.ts";
import { errorText } from "./rust-str.ts";
import * as rules from "./rules.ts";

/** What a test gives the layer instead of the scope's own. */
export interface ImagesEnv {
  /** `fetch`. */
  fetch?: typeof fetch;
  /** Where partial files are kept. */
  partials?: () => Promise<Partials>;
  /** How long an answer may send nothing before it counts as stalled, ms (`STALL_MS`, ../worker/stall.ts). */
  stallMs?: number;
  /** The core takes in a die's other media beside it (a family's module with such a phone). */
  media?: boolean;
}

/** How often a download's progress is posted. */
const EVERY = 256 * 1024;
/** Attempts at a download, as natively. */
const ATTEMPTS = 3;

/** A failure of a transfer another attempt may mend. */
class Transient extends Error {}

/** A server's answer that is not the file: its status. */
class Answered extends Error {
  readonly status: number;
  constructor(message: string, status: number) {
    super(message);
    this.status = status;
  }
}

/** A cancel. */
class Cancelled extends Error {}

/** The credentials a command's envelope carries beside it (module head): `include`, else the browser's default. */
function credentialsOf(data: unknown): RequestCredentials {
  return (data as { credentials?: unknown } | null)?.credentials === "include" ? "include" : "same-origin";
}

/** The lays with their own pair a command's envelope carries beside it (module head). */
function laysOf(data: unknown): readonly rules.Lay[] {
  const lays = (data as { lays?: unknown } | null)?.lays;
  return Array.isArray(lays) ? (lays as readonly rules.Lay[]) : [];
}

/** A member coming down: the image's id, its size, and its place in the image's whole download. */
interface Coming {
  id: string;
  size: number;
  /** The whole download's size, and what came of it before this member, with how much of that was there already. */
  total: number;
  before: number;
  resumed: number;
  /** Where this member resumed. */
  now: number;
}

/** Why a download failed, as a person is told it: where the browser's storage has no room for what comes down or what it
 *  unpacks to, what to do; else the error's own words. */
const failure = (e: unknown): string =>
  (e as { name?: string } | null)?.name === "QuotaExceededError"
    ? "this browser's storage is full. Free some space, then try again (nothing was installed)"
    : errorText(e);

/** A file of `store` as ./rules.ts reads one, and fills one that is empty. Its handle is let go of in between: the core
 *  takes the file by its path. */
class Stored implements rules.Filled {
  readonly path: string;
  private readonly store: Partials;
  private readonly hash: (path: string) => Promise<HashEvent>;
  private file: PartialFile | null = null;
  private filled = 0;

  constructor(store: Partials, path: string, hash: (path: string) => Promise<HashEvent>) {
    this.store = store;
    this.path = path;
    this.hash = hash;
  }

  private async open(): Promise<PartialFile> {
    this.file ??= await this.store.open(this.path);
    return this.file;
  }

  async size(): Promise<number> {
    return (await this.open()).size();
  }

  async read(at: number, n: number): Promise<Uint8Array> {
    return (await this.open()).read(at, n);
  }

  async add(bytes: Uint8Array): Promise<void> {
    (await this.open()).write(this.filled, bytes);
    this.filled += bytes.length;
  }

  /** The core's, which reads the file a block at a time; where the core keeps its files elsewhere, this scope's, of the
   *  file whole. */
  async sha256(): Promise<string> {
    const size = await this.size();
    await this.close();
    const h = await this.hash(this.path);
    return h.sha256 !== null && h.size === size ? h.sha256 : rules.sha256Hex(await this.read(0, size));
  }

  async close(): Promise<void> {
    const f = this.file;
    this.file = null;
    await f?.close();
  }
}

function eventOf(data: unknown): Event | null {
  if (typeof data !== "object" || data === null) {
    return null;
  }
  const e = (data as { event?: unknown }).event;
  return typeof e === "object" && e !== null ? (e as Event) : null;
}

type HashEvent = Extract<Event, { type: "hash" }>;

/** The request id an envelope answers (its `req`), or null. */
function reqOf(data: unknown): number | null {
  const r = (data as { req?: unknown } | null)?.req;
  return typeof r === "number" ? r : null;
}

/** The protocol's action for a rule's. */
const actionOf = (a: rules.Action): ImageOfferAction => (a === "power-on" ? "power_on" : a);

/** A URL's host (`files.ngfxe.com`). */
function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** The protocol's registry of a listing: its index's name, the source's host, its terms and takedown, its skips. */
export function registryOf(l: rules.Listing, source: string): ImageOfferRegistry | undefined {
  if (l.index === null) {
    return undefined;
  }
  return {
    name: l.index.name,
    host: hostOf(source),
    terms: l.index.terms,
    takedown: l.index.takedown,
    skipped: l.skipped,
  };
}

/** The protocol's offer of a manifest (the twin's rows, projected: the words, the action, the key), each row's
 *  source its registry's. */
export function project(
  server: string,
  source: string,
  m: rules.Manifest,
  groups: rules.Group[],
  reg?: ImageOfferRegistry,
  dieKey: (r: rules.Row) => string = (r) => `dies/${rules.imageDie(r, r.factory)}`,
): ImageOffer {
  const sources = reg === undefined ? undefined : [{ name: reg.name, host: reg.host }];
  return {
    server,
    source,
    made: m.made,
    summary: rules.summary(groups),
    error: null,
    groups: groups.map((g) => ({
      title: rules.title(g),
      model: g.model,
      product: g.product,
      rows: g.rows.map((r) => ({
        id: r.id,
        build: r.build,
        firmware: rules.firmwareText(r),
        revision: rules.revision(r),
        board: r.board,
        hwid: r.hwid,
        size: r.size,
        download: r.download,
        made: r.made,
        state: rules.state(r),
        note: rules.note(r),
        notes: r.notes,
        fits: rules.fits(r),
        action: actionOf(rules.action(r)),
        key: r.local.kind === "here" ? dieKey(r) : null,
        ...(sources === undefined ? {} : { sources }),
      })),
    })),
    ...(reg === undefined ? {} : { registry: reg }),
  };
}

/** An offer that did not load: why, and the HTTP status that answered its list where that is why. */
export const failed = (server: string, source: string, error: string, status?: number): ImageOffer => ({
  server,
  source,
  made: "",
  summary: "",
  error,
  ...(status === undefined ? {} : { status }),
  groups: [],
});

/** What `hash` says of an image's die: what storage holds of it. */
export function localOf(img: rules.Image, h: HashEvent): rules.Local {
  if (h.sha256 === null || h.size === null) {
    return { kind: "absent" };
  }
  return h.sha256 === img.image.sha256 && h.size === img.image.size
    ? { kind: "here" }
    : { kind: "other", sha256: h.sha256 };
}

/** What a registry's operator reads about a store on another origin (the images manifest page's section). */
export const STORE_DOCS = "docs/formats/images-manifest.md#serving";

/** Where a `206` resumed: its `Content-Range`'s first byte (`bytes 100-199/200`). */
function rangeStart(v: string | null): number | null {
  const m = v === null ? null : /^\s*bytes\s+(\d+)\s*-/.exec(v);
  return m ? Number(m[1]) : null;
}

/** The layer (module head). */
class Images {
  private readonly out: Port;
  private readonly ask: (command: object, files?: unknown[], req?: number) => void;
  private readonly fetch: typeof fetch;
  private readonly makePartials: () => Promise<Partials>;
  /** How long an answer may send nothing before it counts as stalled (../worker/stall.ts). */
  private readonly stallMs: number;
  private kept: Promise<Partials> | null = null;
  private readonly self: rules.This;
  private readonly keepsMedia: boolean;
  private ready: Promise<void>;
  /** The core's version (its `ready`'s), against which an entry's `requires.ngfxe` is judged. */
  private version = "0.0.0";
  private isReady: () => void = () => undefined;
  private last: {
    server: string;
    source: string;
    manifest: rules.Manifest;
    /** The registry it came from (left out for a manifest with no index). */
    registry?: ImageOfferRegistry;
    /** How the offer was asked, and its downloads are (module head). */
    credentials: RequestCredentials;
    /** The lays it was read with. */
    lays: readonly rules.Lay[];
  } | null = null;
  private readonly running = new Map<string, AbortController>();
  /** The layer's own requests of the core, by id (`LAYER_REQS` and up, never a page's): each gets its answers until it
   *  is done, all kept from the page. */
  private readonly own = new Map<number, (e: Event) => boolean>();
  private lastReq = LAYER_REQS - 1;

  constructor(
    out: Port,
    ask: (command: object, files?: unknown[], req?: number) => void,
    core: CoreModule,
    env: ImagesEnv,
  ) {
    this.out = out;
    this.ask = ask;
    this.fetch = env.fetch ?? ((input, init) => globalThis.fetch(input, init));
    this.makePartials = env.partials ?? defaultPartials;
    this.stallMs = env.stallMs ?? STALL_MS;
    this.keepsMedia = env.media === true;
    this.self = {
      factory: core.factory_revision(),
      machine_behaviour: core.machine_behaviour(),
    };
    this.ready = new Promise((ok) => {
      this.isReady = ok;
    });
  }

  /** A message from the page: taken here (true), or the core's. */
  fromPage(data: unknown): boolean {
    const c = commandOf(data);
    if (c === null) {
      return false;
    }
    switch (c.type) {
      case "catalog":
        void this.catalog(typeof c.server === "string" ? c.server : "", credentialsOf(data), laysOf(data));
        return true;
      case "fetch_image":
        void this.fetchImage(String(c.id), c.replace === true);
        return true;
      case "cancel_image":
        this.running.get(String(c.id))?.abort();
        return true;
      case "hello":
        // a new hello opens storage anew: the layer waits for its `ready`
        this.ready = new Promise((ok) => {
          this.isReady = ok;
        });
        return false;
      default:
        return false;
    }
  }

  /** A message from the core: the layer's own answer (true: kept from the page), or the page's. */
  fromCore(data: unknown): boolean {
    const e = eventOf(data);
    if (e === null) {
      return false;
    }
    if (e.type === "ready") {
      this.version = e.version;
      this.isReady();
    }
    // an answer of the layer's own request (its id), kept from the page
    const req = reqOf(data);
    const take = req === null ? undefined : this.own.get(req);
    if (take === undefined || req === null) {
      return false;
    }
    if (take(e)) {
      this.own.delete(req);
    }
    return true;
  }

  private post(event: Event): void {
    this.out.postMessage({ protocol: PROTOCOL, event }, []);
  }

  private transfer(id: string, transfer: ImageTransfer): void {
    this.post({ type: "image", id, transfer });
  }

  /** Asks the core `command` as the layer's own request: `take` gets each answer with its id until it is done. */
  private request(command: object, take: (e: Event) => boolean, files?: unknown[]): void {
    this.lastReq = this.lastReq >= 0xffff_ffff ? LAYER_REQS : this.lastReq + 1;
    this.own.set(this.lastReq, take);
    this.ask(command, files, this.lastReq);
  }

  /** A stored file's size and SHA-256, from the core. */
  private hash(path: string): Promise<HashEvent> {
    return new Promise((done) => {
      this.request({ type: "hash", path }, (e) => {
        if (e.type !== "hash") return false;
        done(e);
        return true;
      });
    });
  }

  /** Takes files into storage by the core's `import`; returns its report (on a failure, each path left out with its
   *  words). */
  private import(paths: string[], files: (Uint8Array | Blob)[]): Promise<ImportReport> {
    return new Promise((done) => {
      this.request(
        { type: "import", purpose: "images", paths },
        (e) => {
          if (e.type === "import_report") done(reportOf(e));
          else if (e.type === "failed") done(noneTakenIn(paths, e.message));
          else return false;
          return true;
        },
        files,
      );
    });
  }

  /** A die's library row (its key): the core's storage path, the die cache's `dies/`, then where the rules put it. */
  private readonly dieKey = (img: rules.Image | rules.Row): string => `dies/${rules.imageDie(img, this.self.factory)}`;

  /** Where one of an image's other media is kept, in the core's storage. */
  private mediumKey(img: rules.Image, m: rules.Medium): string {
    return `dies/${rules.imageMedium(img, m, this.self.factory)}`;
  }

  /** What storage holds of an image: here only with every medium of it. Its own die with another medium missing or
   *  wrong is half an install, as none: it comes again unasked. */
  private async local(img: rules.Image): Promise<rules.Local> {
    const die = localOf(img, await this.hash(this.dieKey(img)));
    if (die.kind === "here") {
      for (const m of img.media) {
        const h = await this.hash(this.mediumKey(img, m));
        if (h.sha256 !== m.image.sha256 || h.size !== m.image.size) {
          return { kind: "absent" };
        }
      }
    }
    return die;
  }

  private async postOffer(): Promise<void> {
    const last = this.last;
    if (last === null) {
      return;
    }
    await this.ready;
    const locals = new Map<string, rules.Local>();
    for (const img of last.manifest.images) {
      locals.set(img.id, await this.local(img));
    }
    const ours = { ...this.self, lays: last.lays };
    const groups = rules.offer(last.manifest, ours, (img) => locals.get(img.id) ?? { kind: "absent" });
    this.post({
      type: "catalog",
      ...project(last.server, last.source, last.manifest, groups, last.registry, this.dieKey),
    });
  }

  /**
   * Why a fetch of `url` failed with only the browser's "failed" (`e`), when it is a server on another origin that did
   * not let this page read it (module head): the message, what the store must send, and whether another attempt
   * may help; else null.
   */
  private async refused(
    url: string,
    e: unknown,
    credentials: RequestCredentials,
  ): Promise<{ why: string; again: boolean } | null> {
    const said = errorText(e);
    const here = (globalThis as { location?: { origin?: string } }).location?.origin;
    let at: URL;
    try {
      at = new URL(url, here);
    } catch {
      return null;
    }
    if (here !== undefined && here !== "null" && at.origin !== here) {
      // asked with the site's cookies, the server must name this origin and allow them
      const allow =
        credentials === "include"
          ? `Access-Control-Allow-Origin: ${here}, Access-Control-Allow-Credentials: true`
          : "Access-Control-Allow-Origin";
      return {
        why:
          `${url}: the registry at ${at.origin} did not let this page read it, or could not be reached ` +
          `(the browser said: ${said}) — a server on another origin must answer this page's origin with CORS ` +
          `(${allow}, Access-Control-Expose-Headers: Content-Range), and the page's CSP name it ` +
          `in connect-src (${STORE_DOCS})`,
        again: true,
      };
    }
    // the probe is held to the stall's time too: a server that stalls it leaves the failure as the network's
    let probe: Response;
    const ctrl = new AbortController();
    try {
      probe = await within(
        this.fetch(url, { method: "HEAD", redirect: "manual", cache: "no-store", signal: ctrl.signal }),
        this.stallMs,
        () => ctrl.abort(),
        url,
      );
    } catch {
      return null;
    }
    void probe.body?.cancel();
    if (probe.type === "opaqueredirect" || (probe.status >= 300 && probe.status < 400)) {
      return {
        why:
          `${url}: the registry sends this download to its store on another origin, and the store did not let ` +
          `this page read it (the browser said: ${said}) — the store must answer this page's origin with CORS ` +
          `(Access-Control-Allow-Origin, Access-Control-Expose-Headers: Content-Range), and the page's CSP name it ` +
          `in connect-src (${STORE_DOCS})`,
        again: false,
      };
    }
    return null;
  }

  /** A small file whole (a manifest, a stamp), at most `max` bytes. */
  /** A small file (the manifest, a stamp) whole, its headers and each read of its body within the stall's time
   *  (../worker/stall.ts): an answer that stalls is aborted and asked once more, and fails at a second stall. */
  private async getSmall(
    url: string,
    max: number,
    cache: RequestCache,
    credentials: RequestCredentials,
  ): Promise<Uint8Array> {
    for (let attempt = 1; ; attempt++) {
      const ctrl = new AbortController();
      const stall = () => ctrl.abort();
      let resp: Response;
      try {
        resp = await within(this.fetch(url, { cache, credentials, signal: ctrl.signal }), this.stallMs, stall, url);
      } catch (e) {
        if (e instanceof Stalled) {
          if (attempt < 2) {
            continue;
          }
          throw stalledTwice(url, this.stallMs, e);
        }
        const why = (await this.refused(url, e, credentials))?.why;
        throw new Error(why ?? `${url}: ${errorText(e)}`, { cause: e });
      }
      if (resp.status !== 200) {
        throw new Answered(`${url}: the server answered ${resp.status}`, resp.status);
      }
      let b: Uint8Array;
      try {
        b = await bodyWithin(resp, this.stallMs, stall, url);
      } catch (e) {
        if (e instanceof Stalled) {
          if (attempt < 2) {
            continue;
          }
          throw stalledTwice(url, this.stallMs, e);
        }
        throw e;
      }
      if (b.length > max) {
        throw new Error(`${url}: more than ${max} bytes`);
      }
      return b;
    }
  }

  async catalog(
    server: string,
    credentials: RequestCredentials = "same-origin",
    lays: readonly rules.Lay[] = [],
  ): Promise<void> {
    const s = rules.sourceOf(server);
    if (s.kind !== "http") {
      const why = s.kind === "folder" ? "a page reads flash images from an http(s) registry, not a folder" : s.error;
      this.post({ type: "catalog", ...failed(server, "", why) });
      return;
    }
    await this.ready; // the core's version judges an entry's `requires.ngfxe`
    const reads: rules.Reads = { version: this.version, lays };
    let listing: rules.Listing;
    let at = s.manifest;
    try {
      let bytes: Uint8Array;
      try {
        bytes = await this.getSmall(at, rules.MANIFEST_MAX, "no-cache", credentials);
      } catch (e) {
        // a folder with no index: its manifest alone
        const fallback = rules.fallbackOf(at);
        if (!(e instanceof Answered) || e.status !== 404 || fallback === null) {
          throw e;
        }
        at = fallback;
        bytes = await this.getSmall(at, rules.MANIFEST_MAX, "no-cache", credentials);
      }
      listing = rules.readListing(bytes, reads);
    } catch (e) {
      this.post({
        type: "catalog",
        ...failed(server, at, errorText(e), e instanceof Answered ? e.status : undefined),
      });
      return;
    }
    // the parts that may hold flash images, each checked by size and SHA-256; one that fails is skipped and reported
    for (const part of rules.partsOf(listing, reads)) {
      const loc = rules.resolve(at, part.url);
      let why: string | null;
      if ("error" in loc) {
        why = `the registry's part \`${part.url}\`: ${loc.error}`;
      } else {
        try {
          // a part is named by its content: the browser's cache may keep it
          const bytes = await this.getSmall(loc.url, part.size, "default", credentials);
          why = await rules.addPart(listing, part, bytes, reads);
        } catch (e) {
          why = `the registry's part \`${part.url}\`: ${errorText(e)}`;
        }
      }
      if (why !== null) {
        listing.skipped.push(why);
      }
    }
    const reg = registryOf(listing, at);
    this.last = {
      server,
      source: at,
      manifest: listing.manifest,
      credentials,
      lays,
      ...(reg === undefined ? {} : { registry: reg }),
    };
    await this.postOffer();
  }

  private partials(): Promise<Partials> {
    this.kept ??= this.makePartials();
    return this.kept;
  }

  async fetchImage(id: string, replace: boolean): Promise<void> {
    const last = this.last;
    const img = last?.manifest.images.find((i) => i.id === id);
    if (!last || !img) {
      this.transfer(id, {
        kind: "failed",
        why: `\`${id}\` is not in the registry index: read the registry first`,
      });
      return;
    }
    if (this.running.has(id)) {
      return; // coming down already: its events say how it goes
    }
    const abort = new AbortController();
    this.running.set(id, abort);
    let end: ImageTransfer;
    try {
      end = {
        kind: "done",
        key: await this.download(img, last.source, last.credentials, replace, abort.signal),
      };
    } catch (e) {
      end =
        e instanceof Cancelled || abort.signal.aborted ? { kind: "cancelled" } : { kind: "failed", why: failure(e) };
    } finally {
      this.running.delete(id);
    }
    // every `catalog` event answers a `catalog` command: a page that wants the row's new state asks again
    this.transfer(id, end);
  }

  /** The download (module head): the installed die's library row; asked with the offer's `credentials`. */
  private async download(
    img: rules.Image,
    source: string,
    credentials: RequestCredentials,
    replace: boolean,
    signal: AbortSignal,
  ): Promise<string> {
    const why = rules.cannotHash();
    if (why !== null) {
      throw new Error(why); // nothing comes down that could not be checked
    }
    if (img.media.length > 0 && !this.keepsMedia) {
      throw new Error("this page's core keeps no flash image of more than one medium: open its model's page first");
    }
    await this.ready;
    const was = await this.local(img);
    const key = this.dieKey(img);
    if (was.kind === "here" && !replace) {
      return key;
    }
    if (was.kind === "other" && !replace) {
      throw new Error(`storage holds another flash image of ${img.build}: replace it to download this one`);
    }
    const store = await this.partials();
    // the members in turn, their progress one download's; each checked before anything is written outside `.partial`
    const coming: Coming = { id: img.id, size: 0, total: rules.downloadSize(img), before: 0, resumed: 0, now: 0 };
    const parts: string[] = [];
    // each member's content until the core has taken it
    const unpacked: string[] = [];
    try {
      const member = async (
        file: rules.Remote,
        partial: string,
        open: (got: rules.Held, out: rules.Filled) => Promise<rules.Opened>,
      ): Promise<Blob> => {
        const hash = (path: string) => this.hash(path);
        const got = new Stored(store, `dies/${partial}`, hash);
        const out = new Stored(store, temporary(), hash);
        coming.size = file.size;
        await this.member(store, got.path, file, coming, source, credentials, signal);
        unpacked.push(out.path);
        const opened = await open(got, out).finally(() => Promise.all([got.close(), out.close()]));
        if ("error" in opened) {
          await store.remove(got.path); // a file that fails is deleted, never resumed
          throw new Error(`${opened.error} (nothing was installed)`);
        }
        coming.before += file.size;
        coming.resumed += coming.now;
        parts.push(got.path);
        return store.file(opened.die === got ? got.path : out.path);
      };
      const die = await member(img.file, rules.partialOf(img), (got, out) => rules.openImage(img, got, out));
      const files: (Uint8Array | Blob)[] = [];
      const paths: string[] = [];
      for (const m of img.media) {
        files.push(await member(m.file, rules.mediumPartial(img, m), (got, out) => rules.openMedium(m, got, out)));
        paths.push(this.mediumKey(img, m));
      }
      files.push(die);
      paths.push(key);
      if (img.stamp !== null) {
        const at = rules.resolve(source, img.stamp.url);
        if ("error" in at) {
          throw new Error(at.error);
        }
        const stamp = await this.getSmall(at.url, rules.STAMP_MAX, "no-store", credentials);
        const bad = await rules.checkStamp(img, stamp);
        if (bad !== null) {
          throw new Error(`${bad} (nothing was installed)`); // the member stays: it is the manifest's
        }
        files.push(stamp);
        paths.push(`dies/${rules.imageStamp(img, this.self.factory)}`);
      }
      const profile = await this.profile(img, source, credentials);
      if (profile !== null) {
        files.push(profile);
        paths.push(`dies/${rules.imageProfile(img, this.self.factory)}`);
      }
      // where it came from, beside it (the app marks it pre-built)
      files.push(new TextEncoder().encode(`ready-made ${source}\n`));
      paths.push(`dies/${rules.imageDir(img, this.self.factory)}/origin`);
      if (signal.aborted) {
        throw new Cancelled();
      }
      const report = await this.import(paths, files);
      const now = await this.local(img);
      if (now.kind !== "here") {
        // in the core's words: the image there stays where a phone needs it and there is no room for a copy
        const why = report.left_out.map((l) => l.why).join("; ");
        throw new Error(why === "" ? `${key}: storage did not keep the checked flash image` : why);
      }
    } finally {
      for (const p of unpacked) {
        await store.remove(p);
      }
    }
    for (const p of parts) {
      await store.remove(p);
    }
    return key;
  }

  /** The translator's profile that comes with an image, checked; null where the image has none, or where no place gives
   *  the one its listing names: it is worth speed alone, so the image is installed without it and nothing is said. */
  private async profile(img: rules.Image, source: string, credentials: RequestCredentials): Promise<Uint8Array | null> {
    const p = img.profile;
    for (const place of p === undefined ? [] : [p.file.url, ...(p.file.mirrors ?? [])]) {
      const at = rules.resolve(source, place);
      if (p === undefined || "error" in at) {
        continue;
      }
      try {
        const max = Math.max(p.file.size, p.image.size);
        const got = new rules.InMemory(await this.getSmall(at.url, max, "no-store", credentials));
        const out = new rules.InMemory();
        const opened = await rules.openProfile(p, got, out);
        if (!("error" in opened)) {
          return (opened.die === got ? got : out).all();
        }
      } catch {
        // the next place, or none
      }
    }
    return null;
  }

  /** A member down into its part: its place, then its mirrors (one that fails tries the next: the same bytes, so the
   *  part resumes). */
  private async member(
    store: Partials,
    partPath: string,
    file: rules.Remote,
    coming: Coming,
    source: string,
    credentials: RequestCredentials,
    signal: AbortSignal,
  ): Promise<void> {
    const part = await store.open(partPath);
    try {
      const places = [file.url, ...(file.mirrors ?? [])];
      for (let i = 0; ; i++) {
        const loc = rules.resolve(source, places[i] ?? "");
        if ("error" in loc) {
          throw new Error(loc.error);
        }
        try {
          await this.comeDown(coming, loc.url, credentials, part, signal);
          return;
        } catch (e) {
          if (e instanceof Cancelled || signal.aborted || i + 1 >= places.length) {
            throw e;
          }
        }
      }
    } finally {
      await part.close();
    }
  }

  /** The file down into `part` (module head), attempts and all. */
  private async comeDown(
    coming: Coming,
    url: string,
    credentials: RequestCredentials,
    part: PartialFile,
    signal: AbortSignal,
  ): Promise<void> {
    let last: Error | null = null;
    for (let i = 0; i < ATTEMPTS; i++) {
      try {
        await this.once(coming, url, credentials, part, signal);
        return;
      } catch (e) {
        if (!(e instanceof Transient) || signal.aborted) {
          throw e;
        }
        last = e;
      }
    }
    throw last ?? new Error(`${url}: no answer`);
  }

  /** One attempt, its fetch aborted by a cancel (`signal`) or by a stall (../worker/stall.ts: no headers, or no new
   *  byte, for the stall's time; a `Transient`, so the next attempt resumes from the part). */
  private async once(
    coming: Coming,
    url: string,
    credentials: RequestCredentials,
    part: PartialFile,
    signal: AbortSignal,
  ): Promise<void> {
    // a cancel that came while the download waited before this attempt (its "abort" already past): no fetch at all
    if (signal.aborted) {
      throw new Cancelled();
    }
    const ctrl = new AbortController();
    const cancel = () => ctrl.abort();
    signal.addEventListener("abort", cancel, { once: true });
    try {
      await this.attempt(coming, url, credentials, part, signal, ctrl);
    } finally {
      signal.removeEventListener("abort", cancel);
    }
  }

  private async attempt(
    coming: Coming,
    url: string,
    credentials: RequestCredentials,
    part: PartialFile,
    signal: AbortSignal,
    ctrl: AbortController,
  ): Promise<void> {
    const stall = () => ctrl.abort();
    const { size } = coming;
    /** The member's progress as the whole download's. */
    const running = (done: number, resumed: number) => {
      coming.now = resumed;
      this.transfer(coming.id, {
        kind: "running",
        done: coming.before + done,
        total: coming.total,
        resumed: coming.resumed + resumed,
      });
    };
    let have = part.size();
    if (have > size) {
      part.truncate(0); // another file's: start again
      have = 0;
    }
    if (have === size) {
      running(size, size);
      return;
    }
    let resp: Response;
    try {
      resp = await within(
        this.fetch(url, {
          cache: "no-store",
          credentials,
          signal: ctrl.signal,
          ...(have > 0 ? { headers: { Range: `bytes=${have}-` } } : {}),
        }),
        this.stallMs,
        stall,
        url,
      );
    } catch (e) {
      if (signal.aborted) {
        throw new Cancelled();
      }
      if (e instanceof Stalled) {
        throw new Transient(`${url}: no answer for ${stallWords(this.stallMs)}, not even its headers`);
      }
      // a store on another origin that does not let this page read it: reported, and retried only where that helps
      const refused = await this.refused(url, e, credentials);
      if (refused !== null && !refused.again) {
        throw new Error(refused.why, { cause: e });
      }
      throw new Transient(refused?.why ?? `${url}: ${errorText(e)}`);
    }
    let start: number;
    if (resp.status === 206 && have > 0) {
      const from = rangeStart(resp.headers.get("content-range"));
      const length = Number(resp.headers.get("content-length") ?? "NaN");
      // another origin's server may not expose Content-Range: its length says what it sent
      if (from === have || (from === null && length === size - have)) {
        start = have;
      } else {
        part.truncate(0);
        void resp.body?.cancel();
        const at = from === null ? "None" : `Some(${from})`;
        throw new Transient(`${url}: the server resumed at ${at}, not at byte ${have}: starting again`);
      }
    } else if (resp.status === 200) {
      start = 0;
    } else if (resp.status === 416 && have > 0) {
      part.truncate(0);
      throw new Transient(`${url}: the server could not resume the partial file: starting again`);
    } else {
      void resp.body?.cancel();
      const e = `${url}: the server answered ${resp.status}`;
      throw resp.status >= 500 ? new Transient(e) : new Error(e);
    }
    if (start === 0) {
      part.truncate(0);
    }
    const body = resp.body;
    if (body === null) {
      throw new Transient(`${url}: the answer has no body`);
    }
    const reader = body.getReader();
    let done = start;
    let said: number | null = null;
    const say = () => {
      if (said === null || done - said >= EVERY || done === size) {
        said = done;
        running(done, start);
      }
    };
    say();
    // asked anew each time: the signal may be aborted while a read waits
    const cancelled = () => signal.aborted;
    for (;;) {
      if (cancelled()) {
        void reader.cancel();
        throw new Cancelled();
      }
      let r: ReadableStreamReadResult<Uint8Array>;
      try {
        // no new byte for the stall's time: the fetch aborted, and the next attempt resumes from the part
        r = await readWithin(reader, this.stallMs, stall, url);
      } catch (e) {
        if (cancelled()) {
          throw new Cancelled();
        }
        if (e instanceof Stalled) {
          throw new Transient(`${url}: nothing came for ${stallWords(this.stallMs)} at byte ${done} of ${size}`);
        }
        throw new Transient(`${url}: the transfer broke at byte ${done}: ${errorText(e)}`);
      }
      if (r.done) {
        break;
      }
      if (done + r.value.length > size) {
        void reader.cancel();
        part.truncate(0);
        throw new Error(`${url}: more than ${size} bytes`);
      }
      part.write(done, r.value);
      done += r.value.length;
      say();
    }
    if (done !== size) {
      throw new Transient(`${url}: the connection closed at byte ${done} of ${size}`);
    }
  }
}

/** Starts the core's module on `port` behind the pre-built images layer (module head). */
export function startWithImages(port: Port, core: CoreModule, env: ImagesEnv = {}): void {
  let images: Images | null = null;
  interpose(
    port,
    (inner, toModule) => {
      const ask = (command: object, files?: unknown[], req?: number) => {
        toModule({
          data: { protocol: PROTOCOL, command, ...(req !== undefined ? { req } : {}), ...(files ? { files } : {}) },
        } as MessageEvent);
      };
      images = new Images(port, ask, core, env);
      core.start(inner);
      return undefined;
    },
    () => images,
  );
}
