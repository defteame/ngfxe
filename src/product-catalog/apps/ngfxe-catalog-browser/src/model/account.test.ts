// SPDX-License-Identifier: MPL-2.0
// A product type's page: sections through `same_as`, the one-line description, citations and their numbers, and the
// pictures by view and colour, over small documents shaped like the worked examples.
import { describe, expect, it } from "vitest";

import {
  citationsOf,
  filterPictures,
  firstSentence,
  heldOriginalName,
  inheritsFrom,
  missingSides,
  phoneOf,
  pictureFacets,
  pictureGrid,
  pictureSizes,
  pictureWords,
  picturesOf,
  sectionOf,
  sourceParts,
  webSources,
} from "./account.ts";
import { maps } from "./facts.ts";
import type { Fact, PictureFile, ProductDetail, YamlMap } from "./wire.ts";

const fact = (value: string | null, evidence: string, source?: string, note?: string): YamlMap => ({
  value,
  evidence,
  ...(source === undefined ? {} : { source }),
  ...(note === undefined ? {} : { note }),
});

const web = (key: string, publisher: string): YamlMap => ({
  key,
  kind: "nokia",
  publisher,
  title: `${publisher}'s page`,
  date: null,
  url: `https://example.org/${key}`,
  archived: null,
  read: "2026-10-11",
});

// a picture record as the catalog writes one, its original held outside the repository
const picture = (file: string, view: string, colour: string, more: YamlMap = {}): YamlMap => ({
  file,
  original_format: "jpg",
  view,
  colour,
  kind: "Nokia press photo",
  confidence: "high",
  ...more,
});

/** Display copies in the pictures' folder, each at one version. */
const copies = (files: readonly string[]): PictureFile[] => files.map((file) => ({ file, v: "v1", w: null, h: null }));

function detail(id: string, folder: string, facts: YamlMap, files: string[] = []): ProductDetail {
  return {
    id,
    folder,
    folder_path: `/r/${folder}`,
    facts,
    builds: null,
    files: ["builds.yaml", "facts.yaml"],
    pictures: copies(files),
    photo_of: null,
    originals: null,
  };
}

const MODEL = detail(
  "RM-9",
  "bb5/m-rm9",
  {
    about: {
      overview: fact(
        "The M was a music phone, announced on 22 April 2008. It had keys for music.",
        "[W]",
        "maker-2008",
      ),
      after: fact(null, "[U]", undefined, "no source read names a successor"),
      notable: [fact("Three product types", "[C:fw] [W]", "the catalog: identity.relations; db-2008")],
    },
    spec: {
      weight: fact("90 g", "[W]", "db-2008"),
      connectivity: fact("WCDMA 900/2100", "[W]", "maker-2008; db-2008 (the bands)"),
      display: [
        fact("2.0 in, 16.7 million colours", "[W]", "db-2008"),
        fact("2.0 in, 262,144 colours", "[W]", "review"),
      ],
    },
    photos: [picture("bb5/m-rm9/lead.webp", "front", "blue"), picture("bb5/m-rm9/front-red.webp", "front", "red")],
    sources: { web: [web("maker-2008", "The maker"), web("db-2008", "A database")] },
  },
  ["bb5/m-rm9/lead.webp", "bb5/m-rm9/front-red.webp"],
);

const VARIANT = detail("RM-10", "bb5/m-rm10", {
  about: { same_as: "RM-9", variant: fact("The M for Latin America.", "[C:fw]", "the catalog: identity.radio") },
  spec: {
    same_as: "RM-9",
    connectivity: fact("WCDMA 850/1900", "[C:fw] [W]", "the catalog: identity.radio; db-2008"),
  },
  photos: [{ same_as: "RM-9" }],
  sources: { web: [] },
});

describe("a section through its same_as", () => {
  it("shows the model's cells, the type's own written beside same_as over them, its variant first", () => {
    const about = sectionOf(VARIANT.facts?.about, MODEL.facts?.about, ["variant", "overview", "after", "notable"]);
    expect(about.sameAs).toBe("RM-9");
    expect(about.cells.map((c) => [c.key, c.from])).toEqual([
      ["variant", null],
      ["overview", "RM-9"],
      ["after", "RM-9"],
      ["notable", "RM-9"],
    ]);
    const spec = sectionOf(VARIANT.facts?.spec, MODEL.facts?.spec, ["weight", "display", "connectivity"]);
    expect(spec.cells.map((c) => [c.key, c.from, c.statements[0]?.value])).toEqual([
      ["weight", "RM-9", "90 g"],
      ["display", "RM-9", "2.0 in, 16.7 million colours"],
      ["connectivity", null, "WCDMA 850/1900"],
    ]);
    // model not read yet: only the type's own cells
    expect(sectionOf(VARIANT.facts?.spec, undefined, ["weight", "connectivity"]).cells.map((c) => c.key)).toEqual([
      "connectivity",
    ]);
    // a model's variant paragraph is never inherited
    expect(sectionOf({ same_as: "X" }, { variant: fact("theirs", "[W]", "x") }, ["variant"]).cells).toEqual([]);
  });

  it("the one-line description is the overview's first sentence", () => {
    expect(
      firstSentence(
        "The Nokia 6220 was a bar phone for people who work on the move, launched by Nokia on 11 March 2003. Nokia built its case around EDGE.",
      ),
    ).toBe("The Nokia 6220 was a bar phone for people who work on the move, launched by Nokia on 11 March 2003.");
    expect(firstSentence("A 3.5 mm socket and 4,096 colours. Then more.")).toBe("A 3.5 mm socket and 4,096 colours.");
    expect(firstSentence("One sentence alone")).toBe("One sentence alone");
  });
});

describe("the citations", () => {
  it("parts a source at its semicolons, outside brackets: a web key, the catalog's cells, words", () => {
    const keys = new Set(["nokia-2003-03-11", "gsmarena-2004"]);
    expect(
      sourceParts(
        "gsmarena-2004 (the size); nokia-2003-03-11 (the weight; the colours); the catalog: parts.keypad, NPL-3 identity.radio; the user guide's scan; unknown-key-2000",
        keys,
      ),
    ).toEqual([
      { kind: "web", key: "gsmarena-2004", text: "gsmarena-2004 (the size)" },
      { kind: "web", key: "nokia-2003-03-11", text: "nokia-2003-03-11 (the weight; the colours)" },
      {
        kind: "catalog",
        cells: ["parts.keypad", "identity.radio"],
        text: "the catalog: parts.keypad, NPL-3 identity.radio",
      },
      { kind: "other", text: "the user guide's scan" },
      { kind: "other", text: "unknown-key-2000" },
    ]);
    // a web address in a note is not a catalog cell
    expect(sourceParts("the catalog: identity.released (its note: Mobile-review.com's news)", keys)).toEqual([
      {
        kind: "catalog",
        cells: ["identity.released"],
        text: "the catalog: identity.released (its note: Mobile-review.com's news)",
      },
    ]);
  });

  it("numbers the web sources in their lists' order, then the other sources as first cited; C for the catalog", () => {
    const statements: Fact[] = [
      { value: "x", evidence: "[W]", source: "db-2008; a user guide" },
      { value: "y", evidence: "[W]", source: "maker-2008; the catalog: parts.fm" },
      { value: "z", evidence: "[W]", source: "a review; a user guide" },
    ];
    const c = citationsOf(webSources(MODEL.facts), statements);
    expect(c.web.map((w) => w.key)).toEqual(["maker-2008", "db-2008"]);
    expect(c.others).toEqual(["a user guide", "a review"]);
    expect(c.cells).toEqual(["parts.fm"]);
    expect(c.markers("db-2008 (the bands); a user guide").map((m) => m.label)).toEqual(["2", "3"]);
    expect(c.markers("maker-2008; the catalog: parts.fm").map((m) => [m.label, m.target])).toEqual([
      ["1", "maker-2008"],
      ["C", "parts.fm"],
    ]);
    expect(c.markers("a review").map((m) => m.label)).toEqual(["4"]);
    expect(c.markers(undefined)).toEqual([]);
    expect(c.markers("db-2008 (the bands)")[0]?.words).toBe("A database, A database's page — (the bands)");
  });
});

describe("the pictures", () => {
  it("a type's own in its list's order; a variant's same_as gives its model's, from the model's folder", () => {
    const own = picturesOf({ id: MODEL.id, folder: MODEL.folder, facts: MODEL.facts, pictures: MODEL.pictures }, null);
    // every picture in the folder, each with its original's name
    expect(own.map((p) => [p.file, p.from, p.held])).toEqual([
      ["bb5/m-rm9/lead.webp", null, "lead-original.jpg"],
      ["bb5/m-rm9/front-red.webp", null, "front-red-original.jpg"],
    ]);
    const model = { id: MODEL.id, folder: MODEL.folder, facts: MODEL.facts, pictures: MODEL.pictures };
    const inherited = picturesOf({ id: VARIANT.id, folder: VARIANT.folder, facts: VARIANT.facts, pictures: [] }, model);
    expect(inherited.map((p) => [p.folder, p.file, p.from])).toEqual([
      ["bb5/m-rm9", "bb5/m-rm9/lead.webp", "RM-9"],
      ["bb5/m-rm9", "bb5/m-rm9/front-red.webp", "RM-9"],
    ]);
    // a record whose display copy is not in the folder is not shown
    expect(picturesOf({ ...model, pictures: copies(["bb5/m-rm9/lead.webp"]) }, null).map((p) => p.file)).toEqual([
      "bb5/m-rm9/lead.webp",
    ]);
  });

  it("filters by view and colour; the facets in the page's order; the least set's missing sides", () => {
    const pics = picturesOf(
      {
        id: "RH-1",
        folder: "dct4/x",
        facts: {
          photos: [
            picture("dct4/x/lead.jpg", "front", "dark grey"),
            picture("dct4/x/front-pink.jpg", "front", "pink"),
            picture("dct4/x/back-pink.jpg", "back", "pink"),
            picture("dct4/x/angled-pink.jpg", "angled", "pink"),
          ],
        },
        pictures: copies([
          "dct4/x/lead.jpg",
          "dct4/x/front-pink.jpg",
          "dct4/x/back-pink.jpg",
          "dct4/x/angled-pink.jpg",
        ]),
      },
      null,
    );
    expect(pictureFacets(pics)).toEqual({ views: ["front", "back", "angled"], colours: ["dark grey", "pink"] });
    expect(filterPictures(pics, "front", null).map((p) => p.colour)).toEqual(["dark grey", "pink"]);
    expect(filterPictures(pics, null, "pink").map((p) => p.view)).toEqual(["front", "back", "angled"]);
    expect(filterPictures(pics, "back", "dark grey")).toEqual([]);
    expect(missingSides(pics)).toEqual(["side"]);
    expect(missingSides([])).toEqual([]);
    expect(pictureWords(pics[0] ?? { view: null, pose: null, colour: null })).toBe("front · dark grey");
    // the grid: the six sides always, then the other views; a row per colour
    const grid = pictureGrid(pics);
    expect(grid.columns.map((c) => c.words)).toEqual(["front", "back", "left", "right", "top", "bottom", "angled"]);
    expect(grid.rows).toEqual(["dark grey", "pink"]);
    const back = grid.columns[1];
    if (back === undefined) throw new Error("no column");
    expect(grid.at("pink", back).map((p) => p.file)).toEqual(["dct4/x/back-pink.jpg"]);
    expect(grid.at("dark grey", back)).toEqual([]);
  });

  it("a phone that opens has its poses as columns in its side's place", () => {
    const pics = picturesOf(
      {
        id: "RM-2",
        folder: "bb5/f",
        facts: {
          photos: [
            picture("bb5/f/lead.jpg", "front", "black", { pose: "closed" }),
            picture("bb5/f/front-open-black.jpg", "front", "black", { pose: "open" }),
            picture("bb5/f/group.jpg", "group", "black"),
          ],
        },
        pictures: copies(["bb5/f/lead.jpg", "bb5/f/front-open-black.jpg", "bb5/f/group.jpg"]),
      },
      null,
    );
    expect(pictureGrid(pics).columns.map((c) => c.words)).toEqual([
      "front · closed",
      "front · open",
      "back",
      "left",
      "right",
      "top",
      "bottom",
      "group",
    ]);
  });

  it("the sizes and the original's format from the record", () => {
    const [p] = picturesOf(
      {
        id: "A-1",
        folder: "dct4/a",
        facts: {
          photos: [
            picture("dct4/a/lead.jpg", "front", "purple", {
              original_format: "tif",
              width: 534,
              height: 1181,
              file_width: 362,
              file_height: 800,
            }),
          ],
        },
        pictures: copies(["dct4/a/lead.jpg"]),
      },
      null,
    );
    if (p === undefined) throw new Error("no picture");
    expect(pictureSizes(p)).toEqual({ copy: "362 × 800 px", original: "534 × 1181 px", format: "TIFF" });
  });

  it("an original held outside the repository: its name in the originals folder, its format, whether it is served", () => {
    const held = (file: string, more: YamlMap = {}): YamlMap =>
      picture(file, "back", "pink", {
        original_format: "eps",
        sha256: "ab".repeat(32),
        width: 2000,
        height: 3000,
        ...more,
      });
    const facts = {
      photos: [
        picture("dct4/b/lead.jpg", "front", "pink"),
        held("dct4/b/back-pink.jpg"),
        held("dct4/b/left-pink.jpg", { original_format: "tif" }),
      ],
    };
    const files = ["dct4/b/lead.jpg", "dct4/b/back-pink.jpg", "dct4/b/left-pink.jpg"];
    const source = { id: "A-2", folder: "dct4/b", facts, pictures: copies(files) };
    const records = maps(facts.photos);
    expect(records.map(heldOriginalName)).toEqual([
      "lead-original.jpg",
      "back-pink-original.eps",
      "left-pink-original.tif",
    ]);
    // a WebP display copy names its original as a JPEG one does
    expect(heldOriginalName({ ...records[1], file: "dct4/b/back-pink.webp" })).toBe("back-pink-original.eps");
    // null: no original format, or a display copy not named as the catalog names them
    expect(heldOriginalName({ ...records[1], original_format: null })).toBeNull();
    expect(heldOriginalName({ ...records[1], file: "dct4/b/../x.jpg" })).toBeNull();
    expect(heldOriginalName({ ...records[1], file: "dct4/b/back-pink.png" })).toBeNull();
    // no originals served: null; a folder holding one of the three: true for that one alone
    const none = picturesOf(source, null);
    expect(none.map((p) => [p.held, p.heldServed])).toEqual([
      ["lead-original.jpg", null],
      ["back-pink-original.eps", null],
      ["left-pink-original.tif", null],
    ]);
    const served = picturesOf({ ...source, originals: ["back-pink-original.eps"] }, null);
    expect(served.map((p) => p.heldServed)).toEqual([false, true, false]);
    const back = served[1];
    if (back === undefined) throw new Error("no picture");
    expect(pictureSizes(back)).toMatchObject({ original: "2000 × 3000 px", format: "EPS" });
    // a variant's pictures through `phoneOf`, served by its model's originals
    const model = detail("A-2", "dct4/b", facts, files);
    const phone = phoneOf(
      detail("A-3", "dct4/c", { photos: [{ same_as: "A-2" }] }),
      new Map([["A-2", { ...model, originals: ["left-pink-original.tif"] }]]),
    );
    expect(phone.pictures.map((p) => p.heldServed)).toEqual([false, false, true]);
  });
});

describe("the phone whole", () => {
  it("a variant's account, specification, pictures and web sources are its model's where it writes none", () => {
    expect(inheritsFrom(VARIANT.facts)).toEqual(["RM-9"]);
    const phone = phoneOf(VARIANT, new Map([["RM-9", MODEL]]));
    expect(phone.inherits).toEqual(["RM-9"]);
    expect(phone.missing).toEqual([]);
    expect(phone.about.cells[0]?.key).toBe("variant");
    expect(phone.spec.cells.find((c) => c.key === "connectivity")?.from).toBeNull();
    expect(phone.pictures).toHaveLength(2);
    expect(phone.web.map((w) => [w.key, w.from])).toEqual([
      ["maker-2008", "RM-9"],
      ["db-2008", "RM-9"],
    ]);
    // its own statement cites its model's key
    expect(phone.citations.markers("the catalog: identity.radio; db-2008").map((m) => m.label)).toEqual(["C", "2"]);
    // model not read yet: listed as missing, and only the type's own cells
    const alone = phoneOf(VARIANT, new Map([["RM-9", null]]));
    expect(alone.missing).toEqual(["RM-9"]);
    expect(alone.spec.cells.map((c) => c.key)).toEqual(["connectivity"]);
    expect(alone.pictures).toEqual([]);
  });
});
