// SPDX-License-Identifier: MPL-2.0
// The test catalog: a dozen invented product types in the catalog's form (canonical YAML, every required key, an
// inventory, an index), written into a folder by [[writeFixture]], its pictures beside it ([[picturesOf]]). The reader, the filters and the page are tested on
// files shaped like the real ones, with none of their content or counts. Nothing here is Nokia's: the designators,
// models, chips and statements are made up, there is no picture (tests that need one draw it), and the firmware
// digests are counters. The A100 has an account, a specification and a web source; its variant, the A110, inherits
// them (`same_as`) and folds under it in the lists. Three types are in the A-series line, the A100 and the A200 name
// each other as successor and predecessor (the timeline's lineage), and the B300 names a form factor. With `examples`
// the worked examples of `./examples.ts` are added, their pictures drawn by `./pictures.ts`.
//
// The files are not committed: the catalog's YAML takes no comment, so they could carry no licence line. Only
// `test/fixture/SCHEMA.md` is, a page the server serves as it serves the catalog's own.
//
//   node test/fixture.ts --write <folder> [--examples]   writes the fixture, to look at or to serve
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { ABOUT_PARAGRAPHS } from "../src/model/account.ts";
import { parsePartialDate } from "../src/model/dates.ts";
import { cellRows, isMap, rowsOf } from "../src/model/facts.ts";
import { FACTS, GENERATIONS, VERSION, WRAP } from "../src/model/generated/schema.ts";
import type { Yaml, YamlMap } from "../src/model/wire.ts";
import { EXAMPLES, type ExamplePicture } from "./examples.ts";
import { drawPicture } from "./pictures.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const SCHEMA_PAGE = join(HERE, "fixture", "SCHEMA.md");

// ---- the catalog's YAML, written in its canonical form (`ngfxe-catalog-facts`'s `yaml.rs`, `emit`) ----
const quote = (s: string) => `"${s.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
const scalar = (v: Yaml): string =>
  v === null ? "null" : typeof v === "string" ? quote(v) : typeof v === "object" ? "[]" : String(v);
const isBlock = (v: Yaml): boolean => (Array.isArray(v) ? v.length > 0 : isMap(v));

/** A paragraph's lines at `indent`, wrapped greedily at `WRAP` columns (`yaml.rs`, `wrap`); null when folding them
 *  would not give the text back. */
function wrap(text: string, indent: number): string[] | null {
  const width = WRAP - indent;
  if (text === "" || /[\n\r\t]/.test(text) || text.startsWith(" ") || text.endsWith(" ") || text.includes("  "))
    return null;
  const lines: string[] = [];
  let line = "";
  for (const word of text.split(" ")) {
    if (word.length > width) return null;
    if (line !== "" && line.length + 1 + word.length > width) {
      lines.push(line);
      line = "";
    }
    line = line === "" ? word : `${line} ${word}`;
  }
  lines.push(line);
  return lines;
}

/** Writes a map's entries; with `paragraph` (the `about` section), each `value` string as a folded block. */
function emitMap(entries: [string, Yaml][], indent: number, firstInline: boolean, paragraph = false): string {
  let s = "";
  entries.forEach(([k, v], i) => {
    if (!(firstInline && i === 0)) s += " ".repeat(indent);
    const lines = paragraph && k === "value" && typeof v === "string" ? wrap(v, indent + 2) : null;
    if (lines !== null) s += `${k}: >-\n${lines.map((l) => `${" ".repeat(indent + 2)}${l}\n`).join("")}`;
    else s += isBlock(v) ? `${k}:\n${emitBlock(v, indent + 2, paragraph)}` : `${k}: ${scalar(v)}\n`;
  });
  return s;
}

function emitBlock(v: Yaml, indent: number, paragraph = false): string {
  if (isMap(v)) return emitMap(Object.entries(v), indent, false, paragraph);
  let s = "";
  for (const item of Array.isArray(v) ? v : []) {
    s += `${" ".repeat(indent)}- `;
    s += isMap(item) ? emitMap(Object.entries(item), indent + 2, true, paragraph) : `${scalar(item)}\n`;
  }
  return s;
}

/** A document in the catalog's canonical form: a blank line before every top-level block but the first key. */
export function emitYaml(doc: YamlMap): string {
  let s = "";
  Object.entries(doc).forEach(([k, v], i) => {
    if (i > 0 && typeof v === "object" && v !== null) s += "\n";
    s += emitMap([[k, v]], 0, false, k === "about");
  });
  return s;
}

// ---- the inventory ----
const families: YamlMap[] = [
  {
    id: "mad",
    generation: "dct3",
    name: "MAD",
    what: "an invented early die line",
  },
  {
    id: "upp",
    generation: "dct4",
    name: "UPP",
    what: "an invented die line with one DSP",
  },
  {
    id: "tiku",
    generation: "dct4",
    name: "TIKU",
    what: "an invented die line with two DSPs",
  },
  {
    id: "rap",
    generation: "bb5",
    name: "RAP",
    what: "an invented later die line",
  },
];
const nodes: YamlMap[] = [
  {
    id: "mad",
    role: "cellular",
    name: "the MAD node",
    what: "the engine of an early phone",
  },
  {
    id: "upp",
    role: "cellular",
    name: "the UPP node",
    what: "the engine of a UPP phone",
  },
  {
    id: "tiku",
    role: "cellular",
    name: "the TIKU node",
    what: "one die with two DSPs",
  },
  {
    id: "rap",
    role: "cellular",
    name: "the RAP node",
    what: "the engine of a later phone",
  },
  {
    id: "omap1",
    role: "application",
    name: "the first application node",
    what: "an application processor beside a cellular node",
  },
  {
    id: "omap2",
    role: "application",
    name: "the second application node",
    what: "a later application processor",
  },
];
const kinds: YamlMap[] = [
  { id: "soc", title: "Main ASICs and application processors" },
  { id: "core", title: "ARM cores" },
  { id: "dsp", title: "DSPs and their arrangement" },
  { id: "pmic", title: "PMICs" },
  { id: "rf", title: "RF ICs" },
  { id: "memory", title: "Flash, RAM and combo packages" },
  { id: "display", title: "Displays" },
  { id: "display-driver", title: "Display drivers the builds name" },
  { id: "camera", title: "Camera modules" },
  { id: "fm", title: "FM receivers" },
  { id: "bluetooth", title: "Bluetooth" },
];

interface ItemMore {
  names?: string[];
  part_numbers?: string[];
  what?: string;
  processor?: YamlMap;
  note?: string;
  evidence?: string;
}

interface FixtureItem {
  id: string;
  kind: string;
  name: string;
  more: ItemMore;
}

const item = (id: string, kind: string, name: string, more: ItemMore = {}): FixtureItem => ({ id, kind, name, more });

const items: FixtureItem[] = [
  item("zed8-v2", "soc", "ZED8 v2.x", {
    names: ["ZED8 V2.2", "ZED8 V2.6"],
    part_numbers: ["9000001", "9000002"],
    what: "the invented ZED8 die, revisions 2.2 to 2.6",
    note: "v2.2 in the early builds, v2.6 from 2004",
  }),
  item("zed8-v3", "soc", "ZED8 v3.x", {
    names: ["ZED8 V3.5"],
    part_numbers: ["9000003"],
  }),
  item("tik-v1", "soc", "TIK v1"),
  item("rapx", "soc", "RAPX v1.1"),
  item("mad2", "soc", "MAD2 rom4"),
  item("core-a7", "core", "ARM7, big-endian, no MMU"),
  item("core-a9", "core", "ARM9-class with an MMU"),
  item("dsp-l3", "dsp", "one DSP, its program inside the MCU image"),
  item("pow-k", "pmic", "POW-K", {
    names: ["POW-K v4.4"],
    part_numbers: ["9100001"],
  }),
  item("pow-e", "pmic", "POW-E", {
    names: ["POW-E v2.0"],
  }),
  item("ret", "pmic", "RET and TAH"),
  item("rf-alpha", "rf", "ALPHA618", {
    names: ["Alpha"],
    part_numbers: ["9200001"],
  }),
  item("rf-beta", "rf", "BETA73", {
    part_numbers: ["9200002"],
  }),
  item("rf-mystery", "rf", "an RF IC no document names", { evidence: "[U]" }),
  item("rf-cdma", "rf", "a CDMA RF set", {
    what: "the radio of a CDMA phone",
  }),
  item("combo-128", "memory", "128 Mbit NOR + 8 Mbit SRAM combo", {
    part_numbers: ["9300001"],
  }),
  item("combo-64", "memory", "64 Mbit NOR + 4 Mbit SRAM combo"),
  item("disp-128", "display", "colour 128 x 128"),
  item("disp-240", "display", "colour 240 x 320"),
  item("lcd-drv-a", "display-driver", "driver lcd_a"),
  item("cam-cif", "camera", "CIF module behind an accelerator"),
  item("cam-2mp", "camera", "2 megapixel module with its own processor", {
    processor: {
      isa: null,
      program: "host-loaded",
      interface: "a serial camera bus",
      needed_for: "the camera application",
    },
  }),
  item("fm-one", "fm", "FM-ONE receiver"),
  item("bt-one", "bluetooth", "BT-ONE module", {
    processor: { isa: "arm", program: "on-chip", interface: "a UART", needed_for: "Bluetooth" },
  }),
];

// ---- the product types ----
const U = (note: string): YamlMap => ({ value: null, evidence: "[U]", note });
const F = (value: string, evidence = "[C:fw]", source = "a made-up manual p. 1", note?: string): YamlMap => ({
  value,
  evidence,
  source,
  ...(note === undefined ? {} : { note }),
});
const sha = (n: number) => n.toString(16).padStart(64, "0");

interface Build {
  build: string;
  version: string;
  date: string;
  decrypt: string;
  designators: string[];
  asic_ids: string[];
  block_table: string | null;
}

/** A build of the fixture: its digests are its number, so the fixture is the same at every writing. */
function build(
  n: number,
  designator: string,
  version: string,
  date: string,
  decrypt = "supported",
  extra: { designators?: string[]; asic_ids?: string[]; block_table?: string } = {},
): Build {
  return {
    build: sha(0x1000 + n),
    version,
    date,
    decrypt,
    designators: extra.designators ?? [designator],
    asic_ids: extra.asic_ids ?? ["0120"],
    block_table: extra.block_table ?? null,
  };
}

function buildEntry(b: Build, designator: string): YamlMap {
  const id = parseInt(b.build, 16);
  return {
    build: b.build,
    version: b.version,
    version_source: "identity-block",
    date: b.date,
    variant: null,
    status: null,
    decrypt: b.decrypt,
    designators: b.designators,
    asic_ids: b.asic_ids,
    block_table: b.block_table,
    images: [
      {
        role: "mcu",
        name: `${designator.toLowerCase()}${b.version}.img`,
        size: 6_000_000 + id,
        sha256: sha(id + 0x100000),
        decrypt: b.decrypt,
      },
    ],
    dsp_programs:
      b.decrypt === "refused" ? [] : [{ slot: "dsp", at: "0x01000104", size: 524_028, code_id: sha(id + 0x200000) }],
    packages: [{ file: `${designator}_DP_${b.version}.exe`, size: 30_000_000 + id, sha256: sha(id + 0x300000) }],
  };
}

type Use = [item: string, basis: string, from: string[]];

export interface Spec {
  designator: string;
  model: string;
  generation: string;
  family: string;
  nodes: string[];
  radio: string[];
  main_asic: string[];
  pmic: string[];
  hardware: Use[];
  aliases?: string[];
  names?: string[];
  /** The category when it is not a phone (`identity.category`): `car-phone` or `terminal`. */
  category?: string;
  dsp?: string;
  ui?: string;
  label?: string;
  relations?: string;
  radio_text?: string;
  rf_text?: string;
  flash?: string;
  display?: string;
  camera?: string;
  fm?: string;
  bluetooth?: string;
  unusual?: string;
  dates?: string;
  announced?: string;
  released?: string;
  builds?: Build[];
  flash_ids?: string[];
  census?: string;
  packages?: number;
  depth?: string;
  documents?: string;
  readings?: string[];
  conflicts?: YamlMap[];
  questions?: YamlMap[];
  /** The written cells of the account and the specification (the rest are unknowns, or inherited with `same_as`),
   *  and the folder's web sources. */
  about?: YamlMap;
  spec?: YamlMap;
  web?: YamlMap[];
  /** The summary keys the catalog's library would derive from the specification and the pictures. */
  derived?: YamlMap;
  /** For the worked examples (`./examples.ts`): the engineering cells' source, the text of the main ASIC's and the
   *  PMIC's cells, the dates' sources, and either pictures to draw or a `photos` list to write as is (`same_as`). */
  source?: string;
  main_asic_text?: string;
  pmic_text?: string;
  announced_source?: string;
  released_source?: string;
  pictures?: ExamplePicture[];
  photos?: YamlMap[];
}

interface Product {
  folder: string;
  pictures: ExamplePicture[];
  facts: YamlMap & {
    summary: YamlMap;
    hardware: YamlMap[];
    open_questions: { conflicts: YamlMap[]; questions: YamlMap[] };
  };
  builds: YamlMap & { builds: YamlMap[] };
}

/** The specification's cells every type has unless it names a `same_as`, in the schema's order. */
const SPEC_CELLS = cellRows("spec")
  .filter((r) => r.req === "own")
  .map((r) => r.key);

const slug = (s: string) =>
  s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

/** A product type's files from its [[Spec]]: the values it gives, and defaults (mostly unknowns) for the rest. */
function product(p: Spec): Product {
  const builds = p.builds ?? [];
  const first = builds[0];
  const last = builds.at(-1);
  const packages = p.packages ?? builds.length * 3;
  const census = p.census ?? (builds.length > 0 ? "joined" : "none");
  const summary: YamlMap = {
    designator: p.designator,
    aliases: p.aliases ?? [],
    model: p.model,
    names: p.names ?? [p.model],
    generation: p.generation,
    family: p.family,
    nodes: p.nodes,
    radio: p.radio,
    category: p.category ?? "phone",
    main_asic: p.main_asic,
    pmic: p.pmic,
    dsp: p.dsp ?? null,
    ui: p.ui ?? null,
    announced: p.announced ?? null,
    released: p.released ?? null,
    form_factor: null,
    line: null,
    weight_g: null,
    size_mm: null,
    volume_cc: null,
    display_in: null,
    battery_mah: null,
    photos: 0,
    ...p.derived,
    packages,
    mcu_sw_versions: builds.length === 0 ? null : builds.length,
    first_version: first?.version ?? null,
    last_version: last?.version ?? null,
    census,
    builds: builds.length === 0 ? null : builds.length,
    ...(p.depth === undefined ? {} : { depth: p.depth }),
    documents: p.documents ?? "full",
  };
  // both date cells on every product type, an unknown where no date is given
  const dated = (when: string | undefined, url: string, given?: string): YamlMap =>
    when === undefined
      ? U("no source found that states it")
      : F(when, "[W]", given ?? `${url}, read 2026-10-10`, "as the page gives it");
  // engineering statements cite the made-up manual, or a worked example's source
  const fw = (text: string): YamlMap => F(text, "[C:fw]", p.source ?? "a made-up manual p. 1");
  const cell = (text: string | undefined, unknown: string): YamlMap => (text === undefined ? U(unknown) : fw(text));
  // every account and specification cell, an unknown where none is given; a `same_as` section inherits instead
  const unwritten = (keys: string[], given: YamlMap | undefined): YamlMap => {
    const out: YamlMap = Object.hasOwn(given ?? {}, "same_as") ? { same_as: given?.same_as ?? null } : {};
    if (out.same_as === undefined) {
      for (const k of keys) out[k] = U("not written yet");
    }
    return { ...out, ...given };
  };
  const about = unwritten(ABOUT_PARAGRAPHS, p.about);
  if (!Object.hasOwn(about, "same_as") && !Object.hasOwn(about, "notable")) about.notable = [];
  const facts: Product["facts"] = {
    schema: VERSION,
    summary,
    about,
    spec: unwritten(SPEC_CELLS, p.spec),
    photos: p.photos ?? [],
    identity: {
      designator: F(p.designator, "[C]", "the fixture's record row"),
      generation: F(p.generation, "[D]", "the fixture"),
      label: cell(p.label, "no document read prints a label"),
      names: fw(p.names?.join(", ") ?? p.model),
      relations: cell(p.relations, "not read"),
      radio: cell(p.radio_text, "not read"),
      ui_platform: p.ui === undefined ? U("not read") : F(p.ui, "[W]", p.source ?? "an invented list, read 2026-10-08"),
      announced: dated(p.announced, "https://example.org/press/announce", p.announced_source),
      released: dated(p.released, "https://example.org/press/release", p.released_source),
      dates: cell(p.dates, "not read by the document reading"),
      ...(p.category === undefined ? {} : { category: F(p.category, "[D]", "the catalog: identity.names") }),
    },
    silicon: {
      family: fw(`${p.family} (${p.main_asic[0] ?? "no die read"})`),
      main_asic:
        p.main_asic[0] === undefined
          ? U("no document read names the die")
          : fw(p.main_asic_text ?? `${p.main_asic[0]}, an invented marking, code 9000001 (D400)`),
      arm_core: U("not read"),
      clocks: U("not read"),
      dsp: p.dsp === undefined ? U("not read") : F(p.dsp, "[D]", p.source ?? "the fixture, by die class"),
      pmic:
        p.pmic[0] === undefined
          ? U("not read")
          : fw(p.pmic_text ?? `${p.pmic[0]}, an invented package, code 9100001 (D200)`),
      companions: U("not read"),
      rf: cell(p.rf_text, "not read"),
    },
    memory: {
      flash: cell(p.flash, "not read"),
      ram: U("not read"),
      nand_combo: U("not read"),
      card: fw("none"),
      user_drive: U("not read"),
    },
    parts: {
      display: cell(p.display, "not read"),
      keypad: U("not read"),
      camera: fw(p.camera ?? "none"),
      audio: U("not read"),
      fm: fw(p.fm ?? "none"),
      bluetooth: fw(p.bluetooth ?? "none"),
      irda: U("not read"),
      usb: U("not read"),
      connector: U("not read"),
      vibra: U("not read"),
      lights: U("not read"),
      sensors: U("not read"),
      battery: U("not read"),
      unusual:
        p.unusual === undefined
          ? U("nothing noted")
          : F(p.unusual, "[C:fw]", "a made-up manual p. 9", "a remark the search can find"),
    },
    boards: { engine: U("not read"), hwid: U("not read") },
    firmware: {
      census:
        first === undefined || last === undefined
          ? U("no build was read")
          : F(
              `${builds.length} builds; versions ${first.version} to ${last.version}`,
              "[C:fw]",
              "census:fixture builds",
            ),
      library: F(`${packages} packages`, "[C]", "the fixture's record row"),
    },
    hardware: p.hardware.map(([itemId, basis, from]) => ({ item: itemId, basis, from })),
    open_questions: { conflicts: p.conflicts ?? [], questions: p.questions ?? [] },
    sources: {
      readings: p.readings ?? ["reading:fixture", ...(builds.length > 0 ? ["census:fixture"] : [])],
      record: [],
      documents: ["a made-up manual, Issue 1"],
      documents_status: null,
      web: p.web ?? [],
    },
  };
  const buildsDoc: Product["builds"] = {
    schema: VERSION,
    designator: p.designator,
    census,
    library: [
      {
        row: 1,
        designator: p.designator,
        packages,
        mcu_sw_versions: summary.mcu_sw_versions ?? null,
        first_version: summary.first_version ?? null,
        last_version: summary.last_version ?? null,
        source: "the fixture's record row",
      },
    ],
    ...(builds.length > 0 ? { census_packages: builds.length } : {}),
    ...(p.flash_ids === undefined ? {} : { flash_ids: p.flash_ids }),
    builds: builds.map((b) => buildEntry(b, p.designator)),
  };
  return {
    folder: `${p.generation}/${slug(p.model)}-${p.designator.toLowerCase().replace(/[^a-z0-9]/g, "")}`,
    pictures: p.pictures ?? [],
    facts,
    builds: buildsDoc,
  };
}

const upp: Use[] = [
  ["zed8-v2", "both", ["firmware.census", "silicon.main_asic"]],
  ["core-a7", "firmware", ["firmware.census"]],
  ["dsp-l3", "firmware", ["firmware.census"]],
  ["pow-k", "documents", ["silicon.pmic"]],
  ["combo-128", "documents", ["memory.flash"]],
  ["disp-128", "documents", ["parts.display"]],
  ["lcd-drv-a", "firmware", ["firmware.census"]],
];

const SPECS: Spec[] = [
  {
    designator: "ZA-1",
    model: "A100",
    generation: "dct4",
    family: "upp",
    nodes: ["upp"],
    radio: ["gsm"],
    main_asic: ["ZED8 v2.2"],
    pmic: ["POW-K v4.4"],
    dsp: "one DSP, MDI",
    ui: "S40 1st",
    label: "DCT-4",
    radio_text: "tri-band EGSM 900 / GSM 1800 / GSM 1900; GPRS",
    rf_text: 'ALPHA618 ("Alpha"), code 9200001 (N500)',
    flash: "a 128 Mbit NOR + 8 Mbit SRAM combo, code 9300001",
    display: "130x130 passive-matrix colour, 4096 colours",
    camera: "a CIF camera module behind an accelerator",
    fm: "an FM-ONE stereo receiver",
    unusual: "a torch on a spare line",
    announced: "2003-06-17",
    released: "2003-11",
    dates: "L3/L4 Issue 1 2003-10; schematics 1.0 2003-09-02",
    builds: [
      build(1, "ZA-1", "3.10", "26-03-04", "supported", { block_table: sha(0xb10c) }),
      build(2, "ZA-1", "4.40", "28-10-05", "supported", { block_table: sha(0xb10c) }),
    ],
    flash_ids: ["0020:88BE", "0089:8808"],
    hardware: [
      ...upp,
      ["rf-alpha", "documents", ["silicon.rf"]],
      ["cam-cif", "documents", ["parts.camera"]],
      ["fm-one", "documents", ["parts.fm"]],
    ],
    about: {
      overview: F(
        "The A100 was an invented bar phone for people on the move, announced on 17 June 2003 by a made-up maker. Its case was built around a fast packet radio, a small camera and a colour screen, and it added a stereo radio and a wallet for passwords.",
        "[W]",
        "maker-2003-06-17",
      ),
      lineup: F(
        "It came four months after the A090 had brought the same radio to other bands.",
        "[W]",
        "maker-2003-06-17",
      ),
      design: F("A plain bar with a four-way key.", "[W] [C:fw]", "maker-2003-06-17; the catalog: parts.keypad"),
      inside: F(
        "Inside it is a ZED8 v2.2 phone with a POW-K power chip.",
        "[C:fw]",
        "the catalog: silicon.main_asic, silicon.pmic",
      ),
      reception: U("no review read"),
      after: U("no source read names a successor"),
      notable: [
        F("The first of the fixture's phones with a torch on a spare line", "[D]", "the catalog: parts.unusual"),
      ],
    },
    spec: {
      form_factor: F("bar", "[W]", "maker-2003-06-17"),
      dimensions: F("107 x 45 x 19 mm; 76 cc", "[W]", "maker-2003-06-17"),
      weight: F("92 g", "[W]", "maker-2003-06-17"),
      display: F("128 x 128 pixels, 4,096 colours", "[W]", "maker-2003-06-17"),
      battery: F("BX-3, Li-Ion, 720 mAh", "[W]", "maker-2003-06-17"),
      ...Object.fromEntries(SPEC_CELLS.slice(5).map((k) => [k, U("not in the source read")] as [string, YamlMap])),
      // a line and a successor, for the lists' facets and the timeline's lineage
      line: F("A-series", "[W]", "maker-2003-06-17"),
      successor: F(
        "the A200 (ZA-3)",
        "[D]",
        "the catalog: identity.announced",
        "the next of the fixture's A-series by its announcement",
      ),
    },
    web: [
      {
        key: "maker-2003-06-17",
        kind: "nokia",
        publisher: "A made-up maker",
        title: "The A100 is announced",
        date: "2003-06-17",
        url: "https://example.org/press/announce",
        archived: null,
        read: "2026-10-11",
      },
    ],
    derived: {
      form_factor: "bar",
      line: "A-series",
      weight_g: 92,
      size_mm: "107 x 45 x 19",
      volume_cc: 76,
      battery_mah: 720,
    },
  },
  {
    designator: "ZA-2",
    aliases: ["ZA-2X"],
    model: "A110",
    names: ["A110", "A110i"],
    generation: "dct4",
    family: "upp",
    nodes: ["upp"],
    radio: ["gsm"],
    main_asic: ["ZED8 v2.2", "ZED8 v2.6"],
    pmic: ["POW-K v4.4"],
    dsp: "one DSP, MDI",
    ui: "S40 1st",
    label: "DCT-4",
    relations: "same engine as the A100 (ZA-1); the parts list is the ZA-1 one but for the radio",
    radio_text: "GSM 850 / 1900 dual band; GPRS class 6",
    rf_text: "ALPHA618 or BETA73 by hardware id",
    flash: "a 128 Mbit NOR + 8 Mbit SRAM combo, code 9300001",
    display: "130x130 passive-matrix colour, 4096 colours",
    camera: "a CIF camera module behind an accelerator",
    announced: "2003-Q4",
    released: "2004-Q1",
    builds: [
      build(3, "ZA-2", "3.20", "11-05-2004"),
      build(4, "ZA-2", "4.10", "08-10-04"),
      build(5, "ZA-2", "4.50", "17-Nov-05", "partial", { designators: ["ZA-2", "ZA-1"] }),
    ],
    hardware: [
      ...upp,
      ["rf-alpha", "documents", ["silicon.rf"]],
      ["rf-beta", "documents", ["silicon.rf"]],
      ["cam-cif", "documents", ["parts.camera"]],
    ],
    conflicts: [
      {
        about: "silicon.rf",
        kind: "documents",
        record: null,
        finding: "the parts list names ALPHA618, a bulletin BETA73",
        source: "the fixture's lens note",
      },
    ],
    questions: [
      {
        question: "which radio chip a given hardware id carries",
        closes_by: "hardware",
        source: "the fixture's lens note",
      },
    ],
    about: {
      same_as: "ZA-1",
      variant: F("The A100 for the 850 and 1900 MHz bands.", "[C:fw]", "the catalog: identity.radio"),
    },
    spec: { same_as: "ZA-1", market: F("the Americas", "[D]", "the catalog: identity.radio") },
    derived: {
      form_factor: "bar",
      line: "A-series",
      weight_g: 92,
      size_mm: "107 x 45 x 19",
      volume_cc: 76,
      battery_mah: 720,
    },
  },
  {
    designator: "ZA-3",
    model: "A200",
    generation: "dct4",
    family: "upp",
    nodes: ["upp"],
    radio: ["gsm"],
    main_asic: ["ZED8 v3.5"],
    pmic: ["POW-E v2.0"],
    dsp: "one DSP, MDI",
    ui: "S40 2nd",
    label: "DCT4.5",
    radio_text: "GSM 900/1800 dual band",
    rf_text: "BETA73",
    display: "128x160 active-matrix colour",
    announced: "2004",
    builds: [build(6, "ZA-3", "5.01", "02-02-05", "supported", { asic_ids: ["0120", "3168"] })],
    hardware: [
      ["zed8-v3", "both", ["firmware.census", "silicon.main_asic"]],
      ["core-a7", "firmware", ["firmware.census"]],
      ["dsp-l3", "firmware", ["firmware.census"]],
      ["pow-e", "documents", ["silicon.pmic"]],
      ["rf-beta", "documents", ["silicon.rf"]],
      ["combo-64", "prior-work", ["memory.flash"]],
      ["disp-128", "documents", ["parts.display"]],
    ],
    // part of a specification: the line, the weight and the predecessor (the lineage's other end)
    spec: {
      form_factor: F("bar", "[W]", "maker-2004"),
      weight: F("88 g", "[W]", "maker-2004"),
      line: F("A-series", "[W]", "maker-2004"),
      predecessor: F("the A100 (ZA-1)", "[W]", "maker-2004"),
    },
    web: [
      {
        key: "maker-2004",
        kind: "nokia",
        publisher: "A made-up maker",
        title: "The A200 follows the A100",
        date: "2004",
        url: "https://example.org/press/a200",
        archived: null,
        read: "2026-10-11",
      },
    ],
    derived: { form_factor: "bar", line: "A-series", weight_g: 88 },
  },
  {
    designator: "ZB-10",
    model: "B300",
    generation: "dct4",
    family: "tiku",
    nodes: ["tiku"],
    radio: ["gsm"],
    main_asic: ["TIK v1"],
    pmic: ["POW-E v2.0"],
    ui: "S40 2nd",
    label: "DCT4.5",
    radio_text: "GSM 850/900/1800/1900, EDGE",
    display: "128x160 active-matrix colour",
    camera: "a 2 megapixel module with its own processor",
    bluetooth: "a BT-ONE module on a UART",
    census: "locked",
    packages: 9,
    hardware: [
      ["tik-v1", "documents", ["silicon.main_asic"]],
      ["pow-e", "documents", ["silicon.pmic"]],
      ["disp-240", "documents", ["parts.display"]],
      ["cam-2mp", "documents", ["parts.camera"]],
      ["bt-one", "documents", ["parts.bluetooth"]],
    ],
    spec: { form_factor: F("fold", "[C:fw]", "a made-up manual p. 2") },
    derived: { form_factor: "fold" },
  },
  {
    designator: "ZC-5",
    model: "C400 Communicator",
    generation: "dct4",
    family: "upp",
    nodes: ["upp", "omap1"],
    radio: ["gsm"],
    main_asic: ["ZED8 v2.6", "APP1510"],
    pmic: ["POW-K v4.4"],
    ui: "S80 2.0",
    radio_text: "EGSM 900 / GSM 1800 / GSM 1900",
    rf_text: "ALPHA618",
    bluetooth: "a BT-ONE module on a UART",
    builds: [build(7, "ZC-5", "4.02", "14-06-04"), build(8, "ZC-5", "5.22", "09-01-06", "refused")],
    hardware: [...upp, ["rf-alpha", "documents", ["silicon.rf"]], ["bt-one", "documents", ["parts.bluetooth"]]],
  },
  {
    designator: "ZD-7",
    model: "D500",
    generation: "dct4",
    family: "upp",
    nodes: ["upp"],
    radio: ["cdma", "amps"],
    main_asic: ["ZED8 v2.2"],
    pmic: ["POW-K v4.4"],
    ui: "S40 1st",
    radio_text: "CDMA 800 / AMPS 800",
    // a release known only to the year; ZA-1 (month), ZA-2 (quarter) and YA-101 (day) give the other precisions
    released: "2003",
    builds: [build(9, "ZD-7", "1.02", "01-12-03", "plain")],
    hardware: [
      ["zed8-v2", "documents", ["silicon.main_asic"]],
      ["pow-k", "documents", ["silicon.pmic"]],
      ["rf-cdma", "documents", ["silicon.rf"]],
      ["rf-mystery", "documents", ["silicon.rf"]],
    ],
  },
  {
    designator: "ZE-9",
    model: "E600",
    generation: "dct4",
    family: "unknown",
    nodes: [],
    radio: ["gsm"],
    main_asic: [],
    pmic: [],
    documents: "none",
    census: "none",
    packages: 0,
    hardware: [],
    readings: [],
  },
  {
    designator: "YA-100",
    model: "N10",
    generation: "bb5",
    family: "rap",
    nodes: ["rap"],
    radio: ["gsm", "wcdma"],
    main_asic: ["RAPX v1.1"],
    pmic: ["RET", "TAH"],
    ui: "S60 3rd",
    label: "BB5",
    radio_text: "EGSM 850/900/1800/1900 + WCDMA 2100 with HSDPA up to 3.6 Mbit/s",
    display: "240x320 active-matrix colour",
    camera: "a 2 megapixel module with its own processor",
    bluetooth: "a BT-ONE module on a UART",
    depth: "full",
    announced: "2006-09-26",
    released: "2007-03",
    builds: [
      build(10, "YA-100", "10.0.018", "24-04-2007", "plain"),
      build(11, "YA-100", "20.0.019", "07-12-07", "plain"),
    ],
    hardware: [
      ["rapx", "both", ["firmware.census", "silicon.main_asic"]],
      ["core-a9", "firmware", ["firmware.census"]],
      ["ret", "documents", ["silicon.pmic"]],
      ["disp-240", "documents", ["parts.display"]],
      ["cam-2mp", "documents", ["parts.camera"]],
      ["bt-one", "documents", ["parts.bluetooth"]],
    ],
  },
  {
    designator: "YA-101",
    model: "N10b",
    generation: "bb5",
    family: "rap",
    nodes: ["rap"],
    radio: ["gsm", "wcdma"],
    main_asic: ["RAPX v1.1"],
    pmic: ["RET", "TAH"],
    ui: "S60 3rd",
    label: "BB5",
    relations: "the N10's variant for other bands (YA-100)",
    radio_text: "GSM 850/900/1800/1900 + WCDMA 850/1900",
    display: "240x320 active-matrix colour",
    depth: "sampled",
    released: "2007-04-30",
    builds: [build(12, "YA-101", "10.0.018", "02-05-2007", "plain")],
    hardware: [
      ["rapx", "both", ["firmware.census", "silicon.main_asic"]],
      ["core-a9", "firmware", ["firmware.census"]],
      ["ret", "documents", ["silicon.pmic"]],
      ["disp-240", "documents", ["parts.display"]],
    ],
  },
  {
    designator: "YB-200",
    model: "N20",
    generation: "bb5",
    family: "rap",
    nodes: ["rap", "omap2"],
    radio: ["wcdma"],
    main_asic: ["RAPX v1.1", "APP2420"],
    pmic: ["RET", "TAH"],
    ui: "S60 3rd FP1",
    radio_text: "WCDMA 2100",
    display: "240x320 active-matrix colour",
    depth: "listed",
    census: "no-build",
    packages: 4,
    hardware: [
      ["rapx", "documents", ["silicon.main_asic"]],
      ["ret", "documents", ["silicon.pmic"]],
      ["disp-240", "documents", ["parts.display"]],
    ],
  },
  {
    designator: "XA-1",
    model: "3000",
    generation: "dct3",
    family: "mad",
    nodes: ["mad"],
    radio: ["gsm"],
    main_asic: ["MAD2 rom4"],
    pmic: [],
    radio_text: "GSM 900",
    depth: "full",
    builds: [build(13, "XA-1", "05.21", "03-09-99", "plain")],
    hardware: [["mad2", "both", ["firmware.census", "silicon.main_asic"]]],
    dates: "L3/L4 manual Issue 2 dated 09/00",
  },
  {
    designator: "XA-2",
    model: "3001",
    generation: "dct3",
    family: "mad",
    nodes: ["mad"],
    radio: ["tdma", "amps"],
    category: "car-phone",
    main_asic: ["MAD2 rom4"],
    pmic: [],
    radio_text: "TDMA 800 single band + AMPS",
    depth: "full",
    census: "none",
    packages: 0,
    documents: "partial",
    hardware: [["mad2", "documents", ["silicon.main_asic"]]],
    dates: "schematics dated 1998-11",
  },
];

/** The index's `announced_from` and `released_from`: the first day each partial date can mean, as the catalog's
 *  library writes them for sorting. */
function firstDays(p: Product): YamlMap {
  const first = (key: string): string | null => {
    const v = p.facts.summary[key];
    const d = typeof v === "string" ? parsePartialDate(v) : null;
    return d === null ? null : new Date(d.start * 86_400_000).toISOString().slice(0, 10);
  };
  return { announced_from: first("announced"), released_from: first("released") };
}

const SECTIONS = ["identity", "silicon", "memory", "parts", "boards", "firmware"];
const text = (v: Yaml | undefined): string => (typeof v === "string" ? v : "");

/** A product type's generation's place in the catalog's order. */
const generationRank = (p: Product): number =>
  (GENERATIONS as readonly string[]).indexOf(text(p.facts.summary.generation));

/** The keys of a picture's record, in the schema's order. */
const PHOTO_KEYS = rowsOf(FACTS, "photos").map((r) => r.key);

/** Draws a worked example's pictures, adds each display copy to `files`, and returns their records. The display
 *  copy's digest and size are the drawing's; the original's are the record's, else the drawing's. */
function drawPictures(p: Product, files: [string, Uint8Array | string][]): YamlMap[] {
  return p.pictures.map((pic) => {
    const drawn = drawPicture(pic.view, pic.colour, pic.width, pic.height, pic.group);
    const digest = createHash("sha256").update(drawn).digest("hex");
    const file = `${p.folder}/${pic.name}`;
    const r = pic.record;
    const originalSha = typeof r.sha256 === "string" ? r.sha256 : digest;
    const originalBytes = typeof r.bytes === "number" ? r.bytes : drawn.length;
    files.push([file, drawn]);
    const all: YamlMap = {
      ...r,
      file,
      original_format: pic.original,
      view: pic.view,
      ...(pic.pose === undefined ? {} : { pose: pic.pose }),
      ...(pic.colour === null ? {} : { colour: pic.colour }),
      ...(pic.cover === undefined ? {} : { cover: pic.cover }),
      sha256: originalSha,
      bytes: originalBytes,
      width: r.width ?? pic.width,
      height: r.height ?? pic.height,
      file_sha256: digest,
      file_bytes: drawn.length,
      file_width: pic.width,
      file_height: pic.height,
    };
    const record: YamlMap = {};
    for (const key of PHOTO_KEYS) if (Object.hasOwn(all, key)) record[key] = all[key] ?? null;
    return record;
  });
}

/** A test catalog's pictures' folder: `pictures/` beside the catalog's folder. */
export function picturesOf(dir: string): string {
  return join(dir, "..", "pictures");
}

/** Writes the test catalog into `dir` and its pictures into [[picturesOf]] `dir`, emptying both first; with
 *  `examples`, the worked examples too. */
export function writeFixture(dir: string, opts: { examples?: boolean } = {}): void {
  const products = [...SPECS, ...(opts.examples === true ? EXAMPLES : [])].map(product);
  const pictures: [string, Uint8Array | string][] = [];
  for (const p of products) if (p.pictures.length > 0) p.facts.photos = drawPictures(p, pictures);
  const sorted = [...products].sort((a, b) => generationRank(a) - generationRank(b) || (a.folder < b.folder ? -1 : 1));
  const index: YamlMap = {
    schema: VERSION,
    products: sorted.map((p) => {
      const unknown: string[] = [];
      for (const section of SECTIONS) {
        const cells = p.facts[section];
        if (!isMap(cells)) continue;
        for (const [key, cell] of Object.entries(cells)) {
          const list = Array.isArray(cell) ? cell : [cell];
          if (list.every((f) => isMap(f) && f.value === null)) unknown.push(`${section}.${key}`);
        }
      }
      const of = (kind: string) => p.facts.open_questions.conflicts.filter((c) => c.kind === kind).length;
      return {
        folder: p.folder,
        ...p.facts.summary,
        ...firstDays(p),
        hardware: p.facts.hardware.map((h) => text(h.item)),
        conflicts_with_the_record: of("record"),
        conflicts_with_the_firmware: of("firmware"),
        conflicts_in_the_documents: of("documents"),
        questions: p.facts.open_questions.questions.filter((q) => q.closes_by !== "answered").length,
        unknown_cells: unknown,
      };
    }),
  };
  const inventoryItems: YamlMap[] = items.map((i) => ({
    id: i.id,
    kind: i.kind,
    name: i.name,
    names: i.more.names ?? [],
    part_numbers: i.more.part_numbers ?? [],
    what: i.more.what ?? `an invented ${i.kind} part`,
    ...(i.more.processor === undefined ? {} : { processor: i.more.processor }),
    ...(i.more.note === undefined ? {} : { note: i.more.note }),
    evidence: i.more.evidence ?? "[D]",
    source: "the fixture's own reading of its product types' cells",
    products: products
      .filter((p) => p.facts.hardware.some((h) => h.item === i.id))
      .map((p) => text(p.facts.summary.designator)),
  }));
  const corrections: YamlMap = {
    schema: VERSION,
    not_products: [
      {
        designator: "ZZ-00",
        record_row: 9,
        packages: 1,
        evidence: "[D]",
        finding: "not a product type: a string of a flash file's name",
        source: "the fixture",
      },
    ],
    documents_only: [
      {
        designator: "ZQ-4",
        model: "Q900",
        radio: "GSM",
        finding: "a manual covers it and no image names it",
        source: "the fixture",
      },
    ],
    other_platforms: [],
    locked_shelves: [{ shelf: "B300 ZB-10.zip", packages: 9, product_types: ["ZB-10"], source: "the fixture" }],
    family_corrections: [],
  };

  rmSync(dir, { recursive: true, force: true });
  rmSync(picturesOf(dir), { recursive: true, force: true });
  mkdirSync(picturesOf(dir), { recursive: true });
  const write = (rel: string, content: string | Uint8Array, root = dir) => {
    const path = join(root, rel);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content);
  };
  write("SCHEMA.md", readFileSync(SCHEMA_PAGE, "utf8"));
  write("hardware.yaml", emitYaml({ schema: VERSION, families, nodes, kinds, items: inventoryItems }));
  write("corrections.yaml", emitYaml(corrections));
  write("sources.yaml", emitYaml(SOURCES));
  write("index.yaml", emitYaml(index));
  // a family page, beside its generation's folders
  write(
    "dct4/family-tiku.md",
    "<!-- SPDX-License-Identifier: MPL-2.0 -->\n\n# The `tiku` family\n\nAn invented family page: its blocks, its pins, its ladder.\n",
  );
  for (const p of products) {
    write(`${p.folder}/facts.yaml`, emitYaml(p.facts));
    write(`${p.folder}/builds.yaml`, emitYaml(p.builds));
  }
  for (const [rel, content] of pictures) write(rel, content, picturesOf(dir));
}

/** The made-up sources (`sources.yaml`) whose ids the fixture's statements cite. */
const SOURCES: YamlMap = {
  schema: VERSION,
  kinds: [
    { kind: "measurement", description: "the fixture's own measurement of its made-up firmware" },
    { kind: "reading", description: "the fixture's reading of its made-up manuals" },
  ],
  sources: [
    {
      id: "census:fixture",
      kind: "measurement",
      title: "The fixture's firmware census",
      date: "2026-10-08",
      description: "every made-up build of the fixture, read by a made-up census",
    },
    { id: "reading:fixture", kind: "reading", title: "The fixture's reading of its manuals", date: "2026-10-08" },
  ],
};

// run as a program
if (process.argv[1] !== undefined && import.meta.filename === process.argv[1]) {
  let values: { write?: string | undefined; examples?: boolean | undefined } = {};
  try {
    ({ values } = parseArgs({ options: { write: { type: "string" }, examples: { type: "boolean" } }, strict: true }));
  } catch {
    // the usage below
  }
  if (values.write !== undefined) {
    const examples = values.examples === true;
    writeFixture(values.write, { examples });
    const types = SPECS.length + (examples ? EXAMPLES.length : 0);
    console.log(`${values.write}: ${types} product types, ${items.length} inventory items`);
  } else {
    console.error("usage: node test/fixture.ts --write <folder> [--examples]");
    process.exitCode = 2;
  }
}
