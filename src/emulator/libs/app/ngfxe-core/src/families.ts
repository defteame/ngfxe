// SPDX-License-Identifier: MPL-2.0
// The phone families whose web modules a page loads only for them: today the TIKU family (the Nokia 6230), the WD2
// family (the Nokia 7610 and 6600) and the UPP-OMAP1 family (the Nokia 9500 and 7710). Each has its models as
// the factory's table would list them (`cargo xtask gen ts` writes them, ./generated/firmware-<family>.json), the
// worker of its machine module (the LLE module's core with the family: it holds the whole library and runs every phone,
// so a page switches to it while it holds or makes one of the family's phones) and the worker of its factory module (the
// family's packages identified and their images built). A page that never offers the family, or never meets one of its
// phones, downloads none of it.
// Today's modules read none of the TIKU and WD2 families' images: a page tells one by the marks at its head
// (./generated/family-marks.json) before it takes it in. A UPP-OMAP1 phone's is its modem's, an image like today's:
// every module reads what it is, and leaves it out naming the family (`LeftOut.family`), whose module takes it in then.

import marks from "./generated/family-marks.json" with { type: "json" };
import tiku from "./generated/firmware-tiku.json" with { type: "json" };
import uppOmap1 from "./generated/firmware-upp-omap1.json" with { type: "json" };
import wd2 from "./generated/firmware-wd2.json" with { type: "json" };
import lays from "./generated/lays.json" with { type: "json" };
import type { SecondPlace } from "./api.ts";
import type { FlagKey, Support } from "./generated/protocol.ts";
import type { Lay } from "./images/rules.ts";
import { workerName, type WorkerConfig } from "./worker/config.ts";

/** What a phone's second flash memory holds, a NAND kept beside its image: the Gallery alone, so that the phone starts
 *  without it (the 6230's), or its software and its person's files, so that it doesn't (the 9500's disk). */
export type Nand = "gallery" | "system";

/** A family whose modules a page loads only for it. */
export interface Family {
  /** Its name, the catalogue's. */
  readonly name: string;
  /** Its models, as the factory's table would list them. */
  readonly table: Support;
  /** The flag that offers it: `models.early` for the families of released phones, `models.next` for one still being
   *  made (`ngfxe_catalogue::held::UNRELEASED`), which only a development site offers. */
  readonly flag: FlagKey;
  /** What its phones' second flash memory holds, kept beside the image; null for the others, whose whole flash is in the
   *  image (the 7610's die: its two NOR dies end to end). */
  readonly nand: Nand | null;
  /** Where else than in a computer's Chromium its phones have a second worker for one of their processors, of the
   *  places the page leaves to the family (`CoreOptions.secondCore`). A place is named once a phone of the family has
   *  been run that way there. The 6230 has been in Safari's WebKit on a Mac: the same state at the end, and a call in
   *  real time that one worker does not hold. All three have been in Firefox on a computer: the same state at the end,
   *  and more of a call's sound, for the 6230 by far the most. Neither on Android nor in Safari for a 7610 or 6600:
   *  theirs takes about 220 MB of memory. The 9500 and the 7710 have been run that way in Safari's WebKit on a Mac and
   *  in Firefox on a computer, with a second worker for the modem's DSP. On an iPhone or iPad (`"ios"`) and in Firefox
   *  on Android no phone has been run that way yet. */
  readonly secondIn: readonly SecondPlace[];
  /** The logical processors a computer has at the least where its phones have one; left out, as many as ./second.ts
   *  wants for any. */
  readonly leastCores?: number;
}

/** The logical processors a computer has for a phone of several parts to have a second worker: fewer than that serve
 *  the page, its makers and other programs better. Safari names no other number than 4 and 8: 8 for a Mac that has 8 or
 *  more, 4 for every other. The desktop app has its own number (`ngfxe-app-model`'s `threads`). */
const CORES_FOR_SEVERAL = 8;

/** The families, in the catalogue's order. */
export const FAMILIES: readonly Family[] = [
  {
    name: "tiku",
    table: tiku as Support,
    flag: "models.early",
    nand: "gallery",
    secondIn: ["android", "safari", "firefox"],
  },
  { name: "wd2", table: wd2 as Support, flag: "models.early", nand: null, secondIn: ["firefox"] },
  {
    name: "upp-omap1",
    table: uppOmap1 as Support,
    flag: "models.early",
    nand: "system",
    secondIn: ["safari", "firefox"],
    leastCores: CORES_FOR_SEVERAL,
  },
];

/** The families a page offers: each whose flag is on, as `on` says. */
export function familiesOffered(on: (flag: FlagKey) => boolean): readonly Family[] {
  return FAMILIES.filter((f) => on(f.flag));
}

/** The family of the model `product` (a type designator), null for one of today's. */
export function familyOfProduct(product: string): string | null {
  return FAMILIES.find((f) => f.table.models.some((m) => m.product === product))?.name ?? null;
}

/** What the second flash memory of the model `product` holds, kept beside its image (`Family.nand`); null for a model
 *  of one. */
export function nandOf(product: string): Nand | null {
  const family = familyOfProduct(product);
  return FAMILIES.find((f) => f.name === family)?.nand ?? null;
}

/** The family of the build `build` (a build's id, or a die id it names: `<build>[-<variant>][-bare]`), null for one
 *  of today's. An id begins with its model's designator, in small letters and without its dash (`rm12-v4.01.0`), so a
 *  version no build registers, which no table names, is its model's family's too. */
export function familyOfBuild(build: string): string | null {
  const model = build.split("-", 1)[0];
  const begins = (product: string) => product.toLowerCase().replaceAll(/[^a-z0-9]/g, "") === model;
  return FAMILIES.find((f) => f.table.models.some((m) => begins(m.product)))?.name ?? null;
}

/** The family of the board `board` (the catalogue's id: a revision of one of its models), null for one of today's. */
export function familyOfBoard(board: string): string | null {
  if (board === "") return null;
  return (
    FAMILIES.find((f) =>
      f.table.models.some(
        (m) => m.revisions.some((r) => r.board === board) || m.builds.some((b) => b.boards.includes(board)),
      ),
    )?.name ?? null
  );
}

/** The lays with a pair of their own of the families `offered`: what a page judges their pre-built images by, and reads
 *  them with (a registry's `flash-image/2` entries; with no lay, none of them). */
export function laysOf(offered: readonly string[]): readonly Lay[] {
  return lays
    .filter((l) => offered.includes(l.family))
    .map(({ procedure, factory, machine_behaviour }) => ({ procedure, factory, machine_behaviour }));
}

/** Why `family`'s phones have no second worker in `place`, null where they have: none has been run that way there
 *  (`Family.secondIn`), or this computer has too few processors for them (`Family.leastCores`). */
export function secondNot(family: string | undefined, place: SecondPlace): "browser" | "few" | null {
  const of = FAMILIES.find((f) => f.name === family);
  if (place !== "chromium" && !of?.secondIn.includes(place)) return "browser";
  return navigator.hardwareConcurrency < (of?.leastCores ?? 0) ? "few" : null;
}

/** Whether `name` is one of the families. */
export function isFamily(name: string): boolean {
  return FAMILIES.some((f) => f.name === name);
}

/** A family's marks: the bytes its images carry at their head, each at its offset, as the firmware's header rule reads
 *  them (`ngfxe_fw_core`'s; gen ts writes them). The TIKU family's images carry their header's two marks, whether the
 *  image is enciphered or not; the WD2 family's dies their ROM header's base and their core ROM's digest entry. */
interface FamilyMarks {
  readonly family: string;
  readonly marks: readonly { readonly at: number; readonly bytes: readonly number[] }[];
}

const MARKS: readonly FamilyMarks[] = marks.families;

/** How many of a file's first bytes tell its family (`familyOfHead`): to the end of the last mark. */
export const FAMILY_HEAD = Math.max(0, ...MARKS.flatMap((f) => f.marks.map((m) => m.at + m.bytes.length)));

/** The family whose images carry every one of its marks in `head` (a file's first bytes): an image today's modules
 *  cannot read and that family's module can; null for any other file. */
export function familyOfHead(head: Uint8Array): string | null {
  return MARKS.find((f) => f.marks.every((m) => m.bytes.every((b, i) => head[m.at + i] === b)))?.family ?? null;
}

/** The family of the first of `files` whose head carries a family's marks (`familyOfHead`), the files named `.nor`
 *  read first; null where none does. A file shorter than the head is read whole (a family whose marks lie past its end
 *  is not its); a file the browser will not read says nothing. */
export async function familyOfFiles(files: Iterable<Blob>): Promise<string | null> {
  const nor = (f: Blob) => (f instanceof File && /\.nor$/i.test(f.name) ? 0 : 1);
  for (const f of [...files].sort((a, b) => nor(a) - nor(b))) {
    if (f.size === 0) continue;
    let head: Uint8Array;
    try {
      head = new Uint8Array(await f.slice(0, FAMILY_HEAD).arrayBuffer());
    } catch {
      continue;
    }
    const family = familyOfHead(head);
    if (family !== null) return family;
  }
  return null;
}

/** The table `t` with the models of the families `offered` added where it does not list them (a host built with a
 *  family lists them itself), sorted by model as the factory sorts them. */
export function withFamilies(t: Support, offered: readonly string[]): Support {
  const added = FAMILIES.filter((f) => offered.includes(f.name))
    .flatMap((f) => f.table.models)
    .filter((m) => !t.models.some((x) => x.product === m.product));
  if (added.length === 0) return t;
  const models = [...t.models, ...added].sort((a, b) => (a.model < b.model ? -1 : a.model > b.model ? 1 : 0));
  return { ...t, models };
}

/** The worker of `family`'s machine module, its settings in its name as the LLE module's worker reads them (its
 *  translator's makers, for a phone of today's families run in it; its built-in sounds' folder). */
export function familyCoreWorker(family: string, config: WorkerConfig): Worker {
  const name = workerName(true, config);
  switch (family) {
    case "tiku":
      return new Worker(new URL("./worker-tiku.ts", import.meta.url), { type: "module", name });
    case "wd2":
      return new Worker(new URL("./worker-wd2.ts", import.meta.url), { type: "module", name });
    case "upp-omap1":
      return new Worker(new URL("./worker-upp-omap1.ts", import.meta.url), { type: "module", name });
    default:
      throw new Error(`no machine module for the family ${family}`);
  }
}

/** The worker of `family`'s factory module. */
export function familyFactoryWorker(family: string): Worker {
  switch (family) {
    case "tiku":
      return new Worker(new URL("./factory/worker-tiku.ts", import.meta.url), {
        type: "module",
        name: `ngfxe-factory-${family}`,
      });
    case "wd2":
      return new Worker(new URL("./factory/worker-wd2.ts", import.meta.url), {
        type: "module",
        name: `ngfxe-factory-${family}`,
      });
    case "upp-omap1":
      return new Worker(new URL("./factory/worker-upp-omap1.ts", import.meta.url), {
        type: "module",
        name: `ngfxe-factory-${family}`,
      });
    default:
      throw new Error(`no factory module for the family ${family}`);
  }
}
