// SPDX-License-Identifier: MPL-2.0
// The pre-built images' twin held to the Rust: every case `cargo xtask gen ts` wrote from ngfxe-images
// (../src/generated/images-cases.json) run through ../src/images/rules.ts, which must give each answer, messages
// included; and planted wrong cases, which the same comparisons must refuse, so a twin that drifted cannot pass by
// comparing nothing.

import { describe, expect, it } from "vitest";

import raw from "../src/generated/images-cases.json" with { type: "json" };
import { NGFXE_REGISTRY } from "../src/images/ngfxe.ts";
import * as rules from "../src/images/rules.ts";

interface ManifestCase {
  name: string;
  text: string;
  error: string | null;
  prefix?: boolean;
  images?: number;
}
interface RowCase {
  row: rules.Row;
  revision: string;
  firmware: string;
  state: string;
  note: string | null;
  fits: boolean;
  action: rules.Action;
}
interface CatalogueCase {
  name: string;
  manifest: string;
  local: Record<string, rules.Local>;
  groups: { title: string; model: string; product: string; rows: RowCase[] }[];
  summary: string;
}
interface Cases {
  this: rules.This;
  manifests: ManifestCase[];
  fits: { factory: number; machine_behaviour: number; fit: rules.Fit; note: string | null; fits: boolean }[];
  catalogues: CatalogueCase[];
  // the entries as serde writes them (an absent stamp, encoding or date left out): read by the twin's reader
  stamps: { name: string; image: unknown; stamp: string; error: string | null; prefix: boolean }[];
  opens: { name: string; image: unknown; got: string; die: string | null; error: string | null }[];
  sizes: { n: number; text: string }[];
  progress: { done: number; total: number; text: string }[];
  paths: { image: unknown; die: string; stamp: string; partial: string }[];
  sources: { text: string; kind: "http" | "folder" | "error"; manifest: string | null; error: string | null }[];
  resolves: { manifest: string; reference: string; url: string | null; error: string | null }[];
  listings: ListingCase[];
  /** The same of dies of a lay of its own (of two media, and of one), their entries as serde writes them. */
  media: {
    ours: rules.Ours & { lays: rules.Lay[] };
    folder: number;
    rows: { image: unknown; local: rules.Local; is: RowCase }[];
    path: { image: unknown; die: string; stamp: string; medium: string; partial: string; medium_partial: string };
    own_path: { image: unknown; die: string; stamp: string; partial: string };
    stamps: StampsCase;
    own_stamps: StampsCase;
    opens: { name: string; medium: unknown; got: string; is: string | null; error: string | null }[];
    listings: ListingCase[];
  };
  registry: string;
}
interface StampsCase {
  image: unknown;
  cases: { name: string; stamp: string; error: string | null; prefix: boolean }[];
}
interface ListingCase {
  name: string;
  text: string;
  parts: { url: string; text: string }[];
  version: string;
  error: string | null;
  prefix?: boolean;
  made?: string;
  images?: Record<string, unknown>[];
  skipped?: string[];
  registry?: Record<string, unknown> | null;
}

const cases = raw as unknown as Cases;
const bytes = (s: string): Uint8Array => new TextEncoder().encode(s);
const unbase64 = (s: string): Uint8Array => new Uint8Array(Buffer.from(s, "base64"));

/** An entry of a lay of its own: what a manifest's reader takes of it, and its media (none where serde left them out)
 *  and lay. */
function readTwo(v: unknown): rules.Image {
  const o = v as { media?: rules.Medium[]; procedure: string };
  return { ...rules.readImage(v), media: o.media ?? [], procedure: o.procedure };
}

/** A refusal against the case's: equal, or — the parser's own words — starting with it. */
function sameWords(got: string | null, want: string | null, prefix: boolean | undefined): void {
  if (want === null || !prefix) {
    expect(got).toBe(want);
  } else {
    expect(got).not.toBeNull();
    expect(got?.startsWith(want), `${got} starts with ${want}`).toBe(true);
  }
}

/** The twin's reading of a manifest case. */
function manifestCase(c: ManifestCase): void {
  let error: string | null = null;
  let m: rules.Manifest | null = null;
  try {
    m = rules.readManifest(bytes(c.text));
  } catch (e) {
    expect(e).toBeInstanceOf(rules.ManifestError);
    error = (e as Error).message;
  }
  sameWords(error, c.error, c.prefix);
  if (c.error === null) {
    expect(m?.images.length).toBe(c.images);
  }
}

/** An image as serde writes it (empty dates and notes, a null stamp or encoding left out), with its mirrors. */
function imageJson(img: rules.Image): Record<string, unknown> {
  const remote = (r: rules.Remote) => ({
    url: r.url,
    ...(r.encoding === null ? {} : { encoding: r.encoding }),
    size: r.size,
    sha256: r.sha256,
  });
  return {
    id: img.id,
    build: img.build,
    product: img.product,
    model: img.model,
    firmware: img.firmware,
    ...(img.firmware_date === "" ? {} : { firmware_date: img.firmware_date }),
    board: img.board,
    ...(img.board_title === "" ? {} : { board_title: img.board_title }),
    hwid: img.hwid,
    factory: img.factory,
    machine_behaviour: img.machine_behaviour,
    made: img.made,
    image: img.image,
    file: remote(img.file),
    ...(img.stamp === null ? {} : { stamp: remote(img.stamp) }),
    ...(img.notes === "" ? {} : { notes: img.notes }),
    ...(img.media.length === 0
      ? {}
      : { media: img.media.map((m) => ({ name: m.name, image: m.image, file: remote(m.file) })) }),
    ...(img.procedure === "" ? {} : { procedure: img.procedure }),
    ...(img.profile === undefined ? {} : { profile: { image: img.profile.image, file: remote(img.profile.file) } }),
    mirrors: img.file.mirrors ?? [],
    stamp_mirrors: img.stamp === null ? null : (img.stamp.mirrors ?? []),
  };
}

/** The twin's reading of a listing case: the index, its parts, what it offers. */
async function listingCase(c: ListingCase, lays: readonly rules.Lay[] = []): Promise<void> {
  const reads = { version: c.version, lays };
  let l: rules.Listing | null = null;
  let error: string | null = null;
  try {
    l = rules.readListing(bytes(c.text), reads);
  } catch (e) {
    error = (e as Error).message;
  }
  sameWords(error, c.error, c.prefix);
  if (l === null) {
    return;
  }
  for (const p of rules.partsOf(l, reads)) {
    const text = c.parts.find((x) => x.url === p.url)?.text;
    const said =
      text === undefined
        ? `the registry's part \`${p.url}\`: not there`
        : await rules.addPart(l, p, bytes(text), reads);
    if (said !== null) {
      l.skipped.push(said);
    }
  }
  const index = l.index;
  expect({
    made: l.manifest.made,
    images: l.manifest.images.map(imageJson),
    skipped: l.skipped,
    registry:
      index === null
        ? null
        : {
            name: index.name,
            sequence: index.sequence,
            terms: index.terms,
            takedown: index.takedown,
            homepage: index.homepage,
            publisher: index.publisher?.name ?? null,
            signing: index.signing?.key ?? null,
            parts: rules.partsOf(l, reads).map((p) => p.url),
          },
  }).toEqual({ made: c.made, images: c.images, skipped: c.skipped, registry: c.registry });
}

function manifestOf(name: string): rules.Manifest {
  const c = cases.manifests.find((m) => m.name === name);
  if (!c) {
    throw new Error(`no manifest case ${name}`);
  }
  return rules.readManifest(bytes(c.text));
}

/** The twin's offer of an offer case. */
function catalogueCase(c: CatalogueCase): void {
  const m = manifestOf(c.manifest);
  const groups = rules.offer(m, cases.this, (img) => c.local[img.id] ?? { kind: "absent" });
  expect(
    groups.map((g) => ({
      title: rules.title(g),
      model: g.model,
      product: g.product,
      rows: g.rows.map((r) => ({
        row: r,
        revision: rules.revision(r),
        firmware: rules.firmwareText(r),
        state: rules.state(r),
        note: rules.note(r),
        fits: rules.fits(r),
        action: rules.action(r),
      })),
    })),
  ).toEqual(c.groups);
  expect(rules.summary(groups)).toBe(c.summary);
}

describe("the ready-made images' rules, held to ngfxe-images by its cases", () => {
  it("has cases of every kind", () => {
    for (const k of ["manifests", "fits", "catalogues", "stamps", "opens", "sizes", "progress", "paths"] as const) {
      expect(cases[k].length, k).toBeGreaterThan(0);
    }
    expect(cases.manifests.filter((c) => c.error !== null).length).toBeGreaterThan(30);
  });

  for (const c of cases.manifests) {
    it(`reads a manifest as the Rust does: ${c.name}`, () => manifestCase(c));
  }

  it("judges every fit as the Rust does", () => {
    for (const c of cases.fits) {
      const m = manifestOf("one image");
      const img = { ...m.images[0], factory: c.factory, machine_behaviour: c.machine_behaviour } as rules.Image;
      const r = rules.rowOf(img, cases.this, { kind: "absent" });
      expect({ fit: r.fit, note: rules.note(r), fits: rules.fits(r) }).toEqual({
        fit: c.fit,
        note: c.note,
        fits: c.fits,
      });
    }
  });

  for (const c of cases.catalogues) {
    it(`groups and orders a catalogue as the Rust does: ${c.name}`, () => catalogueCase(c));
  }

  for (const c of cases.stamps) {
    it(`checks a stamp as the Rust does: ${c.name}`, async () => {
      sameWords(await rules.checkStamp(rules.readImage(c.image), bytes(c.stamp)), c.error, c.prefix);
    });
  }

  for (const c of cases.opens) {
    it(`opens what came down as the Rust does: ${c.name}`, async () => {
      const r = await rules.openImage(
        rules.readImage(c.image),
        new rules.InMemory(unbase64(c.got)),
        new rules.InMemory(),
      );
      if ("die" in r) {
        expect(c.error).toBeNull();
        expect(await r.die.sha256()).toBe(c.die);
      } else {
        expect(r.error).toBe(c.error);
      }
    });
  }

  it("says sizes and progress as the Rust does", () => {
    for (const c of cases.sizes) {
      expect(rules.sizeText(c.n)).toBe(c.text);
    }
    for (const c of cases.progress) {
      expect(rules.progressText(c.done, c.total)).toBe(c.text);
    }
  });

  it("puts a die, its stamp and its partial file where the Rust does", () => {
    for (const c of cases.paths) {
      const img = rules.readImage(c.image);
      // an image of one medium goes to its own revision's folder, whatever this ngfxe's
      const rev = cases.media.folder + 5;
      expect([rules.imageDie(img, rev), rules.imageStamp(img, rev), rules.partialOf(img)]).toEqual([
        c.die,
        c.stamp,
        c.partial,
      ]);
    }
  });

  it("judges, places, checks and opens a die of a lay of its own as the Rust does", async () => {
    const { ours, folder, rows, path, own_path, stamps, own_stamps, opens } = cases.media;
    expect(rows.filter((c) => readTwo(c.image).media.length === 0).length).toBeGreaterThan(1);
    for (const c of rows) {
      const img = readTwo(c.image);
      const r = rules.rowOf(img, rules.oursOf(ours, img), c.local);
      expect({
        row: r,
        revision: rules.revision(r),
        firmware: rules.firmwareText(r),
        state: rules.state(r),
        note: rules.note(r),
        fits: rules.fits(r),
        action: rules.action(r),
      }).toEqual(c.is);
      expect(rules.imageDie(r, folder)).toBe(rules.imageDie(img, folder));
    }
    const img = readTwo(path.image);
    const [m] = img.media;
    if (m === undefined) throw new Error("a case of two media without its other");
    expect({
      image: path.image,
      die: rules.imageDie(img, folder),
      stamp: rules.imageStamp(img, folder),
      medium: rules.imageMedium(img, m, folder),
      profile: rules.imageProfile(img, folder),
      partial: rules.partialOf(img),
      medium_partial: rules.mediumPartial(img, m),
    }).toEqual(path);
    const own = readTwo(own_path.image);
    expect(rules.ofOwnLay(own) && own.media.length === 0).toBe(true);
    expect({
      image: own_path.image,
      die: rules.imageDie(own, folder),
      stamp: rules.imageStamp(own, folder),
      partial: rules.partialOf(own),
    }).toEqual(own_path);
    expect(stamps.cases.filter((c) => c.error !== null).length).toBeGreaterThan(5);
    expect(own_stamps.cases.some((c) => c.error !== null)).toBe(true);
    for (const s of [stamps, own_stamps]) {
      for (const c of s.cases) {
        sameWords(await rules.checkStamp(readTwo(s.image), bytes(c.stamp)), c.error, c.prefix);
      }
    }
    for (const c of opens) {
      const got = new rules.InMemory(unbase64(c.got));
      const r = await rules.openMedium(c.medium as rules.Medium, got, new rules.InMemory());
      expect("die" in r ? { is: await r.die.sha256(), error: null } : { is: null, error: r.error }).toEqual({
        is: c.is,
        error: c.error,
      });
    }
  });

  it("reads dies of a lay of its own only with their lay, as the Rust does, words included", async () => {
    const [without, ...withLay] = cases.media.listings;
    if (without === undefined) throw new Error("no listing of dies of a lay of its own");
    // as an app from before them: the same images, no part asked for, nothing said
    await listingCase(without);
    expect([without.images?.length, without.skipped?.length, without.registry?.parts]).toEqual([1, 0, []]);
    expect(withLay.some((c) => (c.skipped?.length ?? 0) > 9)).toBe(true);
    const profiles = withLay.map((c) => (c.images ?? []).filter((i) => i.profile !== undefined).length);
    expect(
      profiles.reduce((n, x) => n + x, 0),
      "a translator's profile, read once",
    ).toBe(1);
    for (const c of withLay) {
      await listingCase(c, cases.media.ours.lays);
    }
  });

  it("finds a manifest and resolves its references as the Rust does", () => {
    for (const c of cases.sources) {
      const s = rules.sourceOf(c.text);
      expect({ text: c.text, ...s }).toEqual({
        text: c.text,
        kind: c.kind,
        ...(c.kind === "http" ? { manifest: c.manifest } : {}),
        ...(c.kind === "error" ? { error: c.error } : {}),
      });
    }
    for (const c of cases.resolves) {
      const r = rules.resolve(c.manifest, c.reference);
      expect(r).toEqual(c.error === null ? { url: c.url } : { error: c.error });
    }
  });

  it("names ngfxe's public registry as the Rust does", () => {
    expect(NGFXE_REGISTRY).toBe(cases.registry);
  });

  it("reads a registry's index, its parts and its flash images as the Rust does, words included", async () => {
    expect(cases.listings.length).toBeGreaterThan(5);
    expect(cases.listings.some((c) => c.error === null && (c.skipped?.length ?? 0) > 10)).toBe(true);
    for (const c of cases.listings) {
      await listingCase(c);
    }
  });

  it("refuses planted wrong cases: the comparisons compare", async () => {
    const refused = cases.manifests.find((c) => c.error !== null && !c.prefix);
    const read = cases.manifests.find((c) => c.error === null);
    const catalogue = cases.catalogues.find((c) => c.groups.length > 1);
    const stamp = cases.stamps.find((c) => c.error !== null && !c.prefix);
    if (!refused || !read || !catalogue || !stamp) {
      throw new Error("the cases lack what the planted ones are made from");
    }
    expect(() => manifestCase({ ...refused, error: `${refused.error} (planted)` })).toThrow();
    expect(() => manifestCase({ ...read, error: "the manifest's fields: planted" })).toThrow();
    const reordered = structuredClone(catalogue);
    reordered.groups.reverse();
    expect(() => catalogueCase(reordered)).toThrow();
    const reworded = structuredClone(catalogue);
    const row = reworded.groups[0]?.rows[0];
    if (row) {
      row.state = "planted";
    }
    expect(() => catalogueCase(reworded)).toThrow();
    const got = await rules.checkStamp(rules.readImage(stamp.image), bytes(stamp.stamp));
    expect(() => sameWords(got, `${stamp.error} (planted)`, false)).toThrow();
    const listed = cases.listings.find((c) => (c.skipped?.length ?? 0) > 3);
    if (!listed?.skipped) {
      throw new Error("the cases lack a listing with skips");
    }
    await expect(listingCase({ ...listed, skipped: [...listed.skipped].reverse() })).rejects.toThrow();
    await expect(listingCase({ ...listed, images: [] })).rejects.toThrow();
  });
});
