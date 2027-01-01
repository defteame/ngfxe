// SPDX-License-Identifier: MPL-2.0
// The files a build is made from, as its card says them. Pure: the core's table of a build's files and the files
// offered in, the card's rows out, and what the build still waits for (the card shows Build once it waits for none). No
// data package installer holds a product file [C]: service software saves it from a phone.
//
// A file is in one of three states:
// - needed: the build waits for it; its row says so and where it comes from, and a product file's has *Add a product
//   file…* (an only installer's row has no button: its card exists only while it is held);
// - optional: the build runs without it (the factory makes the permanent memory's content itself); its row offers it;
// - added: given and ticked; a product file's row says what it does.
//
// Needed or optional comes from the table's row (`needOf`: its `optional`), so a new model changes data, not this
// layout. The words come from a file's kind, not a model.
//
// A package's files given loose (the main flash file and the tested variant's language and content packs, loose, in a
// folder or in an archive) stand for the installer. The factory identifies each by content (`FirmwareFile.members`);
// the installer's row then says what is still needed (`looseSetOf`) and is added once all are there: the reference
// variant's, or another variant whole, which the card's variant line names and the build makes as an untested variant.
// An early phone's package has no content pack (`BuildSupport.no_content`): its language pack is a whole variant, or
// with the NAI file of its letters where the package lays one (`BuildSupport.nai`, the 1600's), asked for by its name.
// The rule is the factory's (`ngfxe_emu_factory::set::recipe`).
//
// A build whose package is taken by its files' names (`BuildSupport.package_files`: they say too little of themselves)
// is given unpacked once each of them is there, and its row asks for the others by name.
//
// A phone with an application engine (`BuildSupport.engine`) is given unpacked as its modem's file, its phone's software
// and one language file, with the user disk of that file's number and the flash loader where its packages have them. A
// modem's file doesn't say with which version it goes (`FirmwareFile.modem_of`): it counts for every version of its
// phone no build registers (`offeredFor`).
//
// A version whose tested variant lies in a package of its own has a second installer (`variant_installer`): its row is
// added by a file that holds that variant, needed beside the first installer, and optional where the variant chosen is one
// the first holds itself. Either installer alone makes the card, and the other's row asks for it by name.
//
// A version whose own package lacks the flash loader the phone's memory is written with takes it from another phone's
// package (`loader_package`): its row asks for that one by name, and a file that holds the loader adds it
// (`FirmwareFile.loader_of`). That package alone makes no card: it is not the phone's.
//
// A version no build registers has no table row: its row comes with the file that names it (`FirmwareFile.unlisted`,
// gathered by `unlistedOf`), and a product file of its model serves it too (`offeredFor`).

import type {
  BuildSupport,
  EngineFiles,
  FileRole,
  FirmwareFile,
  FlashMember,
  ModelSupport,
  PackageFile,
  VariantOffer,
} from "../../core/types";

/** Whether a build waits for a file. */
export type FileNeed = "needed" | "optional";

/** A file's state on its build's card. */
type FileState = FileNeed | "added";

/** A row of a build's card. */
interface NeededFile {
  file: PackageFile;
  state: FileState;
  /** It does not come inside the installer: the person adds it apart. */
  separate: boolean;
  /** What its row says in its state (null: nothing beyond its name and tick). */
  words: string | null;
  /** Its row's button while it is not added; null: none (an installer's, whose card exists only while it is held). */
  add: string | null;
  /** The file given for it (its own name). For the installer's row given as loose files, the one with the phone's
   *  software. */
  given: FirmwareFile | null;
  /** The build's next step where the row words it itself (loose files still incomplete); null: the row's name says it.
   */
  next: string | null;
}

/** Whether a build waits for a file of the table. */
export function needOf(file: PackageFile): FileNeed {
  return file.optional === true ? "optional" : "needed";
}

/** Whether a file of this kind comes apart from the installer (every kind but the installer). */
export function isSeparate(role: FileRole): boolean {
  return role !== "installer";
}

/** Whether a file of this kind is an installer: a version's own, or its second one. */
export function isInstaller(role: FileRole): boolean {
  return role === "installer" || role === "variant_installer";
}

/** Whether a file of this kind is a data package, which goes by an installer's names and forms: a version's own, its
 *  second one, or another phone's. */
export function isPackage(role: FileRole): boolean {
  return isInstaller(role) || role === "loader_package";
}

/** Whether a file of this kind makes the cards of its builds: a product file and another phone's package wait for the
 *  phone's own. */
export function makesCard(role: FileRole): boolean {
  return role !== "product_file" && role !== "loader_package";
}

/** What a file's row says in each state, by kind (the factory's words, as the command line has them), and its button
 *  (null: none). */
export const ROW_WORDS: Record<FileRole, Record<FileState, string | null> & { add: Record<FileNeed, string | null> }> =
  {
    // a card exists only while its installer is held: its row never asks for it (but a first of two: FIRST_WORDS)
    installer: {
      needed: null,
      optional: null,
      added: null,
      add: { needed: null, optional: null },
    },
    variant_installer: {
      needed: "Needed to build: the tested variant is in this second installer.",
      optional: "The tested variant is in this second installer; the variant below needs only the first.",
      added: null,
      add: { needed: "Add the second installer…", optional: "Add the second installer…" },
    },
    loader_package: {
      needed: "Needed to build: the phone's memory is written with the flash loader in it.",
      optional: null,
      added: "Only its flash loader is used.",
      add: { needed: "Add this package…", optional: null },
    },
    product_file: {
      needed: "Needed to build: saved from a phone by service software.",
      optional: "Optional.",
      added: "Your product file: the phone starts from it.",
      add: { needed: "Add a product file…", optional: "Add a product file…" },
    },
    // loose files have no row of their own (`looseWords` words them in the installer's row)
    flash_file: {
      needed: null,
      optional: null,
      added: null,
      add: { needed: null, optional: null },
    },
  };

/** What the first installer's row says in place of that where a version has a second one, which makes the card too. */
export const FIRST_WORDS: (typeof ROW_WORDS)["installer"] = {
  needed: "Needed to build: the phone's software is in this installer.",
  optional: null,
  added: null,
  add: { needed: "Add the installer…", optional: null },
};

/** What of a build's package the loose files hold (`looseSetOf`). */
interface LooseSet {
  /** The file with the phone's software (its main image), if any. */
  main: FirmwareFile | null;
  /** The tested variant's language pack is among them. */
  language: boolean;
  /** That variant's content is among them (by the id its name gives, or the one content whose name gives none), or the
   *  build has none. */
  content: boolean;
  /** The other variants' language pack ids among them (`E`), each once. */
  others: string[];
  /** Those whose content is here too, or that have none, with their NAI file where the build lays one: another variant
   *  whole, built as that variant. */
  whole: string[];
  /** The tested variant's NAI file is among them, or the build lays none. */
  nai: boolean;
  /** The language packs here whose NAI file is not, the tested variant's first: each pack's id and that file's name. */
  lacking: { pack: string; file: string }[];
  /** The NAI files here whose language pack is not: each one's name and its pack's id. */
  spare: { pack: string; name: string }[];
  /** The build lays a NAI file beside its language pack. */
  naiLaid: boolean;
  /** The operators' contents among them, by name: a name that does not say which language pack it goes with. */
  operators: string[];
  /** Of a package taken by its files' names, or of a phone with an application engine: those not among them. Absent for
   *  every other build. */
  missing?: string[];
  files: FirmwareFile[];
}

/** What the loose files `flash` hold of build `b`, a phone with an application engine whose files are `engine`. A file of
 *  a registered build under its own name counts by it too, and a second installer held holds the language files. */
function engineSetOf(
  b: BuildSupport,
  engine: EngineFiles,
  flash: readonly [FirmwareFile, FlashMember][],
  offered: readonly FirmwareFile[],
  files: FirmwareFile[],
): LooseSet {
  const same = (x: string, y: string | undefined) => x.toLowerCase() === y?.toLowerCase();
  const of = (kind: FlashMember["kind"], name: string | undefined) =>
    flash.filter(([, m]) => m.kind === kind || (m.kind === "package_file" && same(m.name, name)));
  const core = of("engine_core", engine.core);
  const disks = of("content_pack", engine.user_disk);
  const numberOf = (m: FlashMember) => m.pack ?? /\d+$/.exec(m.name)?.[0] ?? "";
  const numbers = disks.map(([, m]) => numberOf(m));
  const variants = of("language_pack", engine.variant).map(([, m]) => m);
  const whole = variants.filter((m) => engine.user_disk === undefined || numbers.includes(numberOf(m)));
  const tested = (m: FlashMember) => m.reference === true || same(m.name, engine.variant);
  // the user disk of a language file here: its name with the other letter (RA2n5227.l16, RA2n5227.u16)
  const diskOf = (m: FlashMember) => m.name.replace(/\.[a-z]+(\d+)$/i, ".u$1");
  const second = offered.some((o) => (o.without_software ?? []).includes(b.build));
  const loader = (name: string) =>
    flash.some(([, m]) => same(m.name, name)) || offered.some((o) => (o.loader_of ?? []).includes(b.build));
  const missing: string[] = [];
  if (of("main_image", engine.modem).length === 0) missing.push(engine.modem);
  if (core.length === 0) missing.push(engine.core);
  if (!second && whole.length === 0) {
    if (variants.length > 0) missing.push(variants.map(diskOf).join(" or "));
    else missing.push(engine.variant, ...(engine.user_disk !== undefined ? [engine.user_disk] : []));
  }
  if (engine.loader !== undefined && !loader(engine.loader)) missing.push(engine.loader);
  const others = whole.filter((m) => !tested(m)).map(numberOf);
  return {
    main: core[0]?.[0] ?? null,
    language: second || whole.some(tested),
    content: true,
    others,
    whole: others,
    nai: true,
    lacking: [],
    spare: [],
    naiLaid: false,
    operators: [],
    missing,
    files,
  };
}

/** What of build `b`'s package the loose files `offered` hold, or null where none holds any. */
export function looseSetOf(b: BuildSupport, offered: readonly FirmwareFile[]): LooseSet | null {
  const of: [FirmwareFile, FlashMember][] = offered
    .filter((o) => o.role === "flash_file")
    .flatMap((o) =>
      (o.members ?? []).filter((m) => m.builds.includes(b.build)).map((m): [FirmwareFile, FlashMember] => [o, m]),
    );
  const flash = of.filter(([, m]) => m.kind !== "product_type" && m.kind !== "product_code");
  if (flash.length === 0) return null;
  const contents = flash.filter(([, m]) => m.kind === "content_pack" || m.kind === "content_image");
  const others: string[] = [];
  for (const [, m] of flash) {
    if (m.kind === "language_pack" && m.reference === false && m.pack && !others.includes(m.pack)) others.push(m.pack);
  }
  const files: FirmwareFile[] = [];
  for (const [o] of flash) if (!files.includes(o)) files.push(o);
  if (b.engine !== undefined) return engineSetOf(b, b.engine, flash, offered, files);
  const alone = b.no_content === true;
  const same = (x: string | undefined, y: string) => x?.toLowerCase() === y.toLowerCase();
  const names = b.package_files ?? [];
  const missing = names.filter((n) => !flash.some(([, m]) => same(m.name, n)));
  const nais = flash.filter(([, m]) => m.kind === "nai").map(([, m]) => m);
  const naiHere = (l: string) => b.nai === undefined || nais.some((m) => same(m.pack, l));
  const whole = others.filter(
    (l) => naiHere(l) && (alone || contents.some(([, m]) => m.reference === false && same(m.pack, l))),
  );
  const tested = flash.find(([, m]) => m.kind === "language_pack" && m.reference === true)?.[1].pack;
  const packs = tested !== undefined ? [tested, ...others] : others;
  return {
    main: flash.find(([, m]) => m.kind === "main_image")?.[0] ?? null,
    language: flash.some(([, m]) => m.kind === "language_pack" && m.reference === true),
    nai: tested === undefined ? b.nai === undefined : naiHere(tested),
    lacking: packs
      .filter((l) => !naiHere(l))
      .map((l) => ({ pack: l.toUpperCase(), file: (b.nai ?? "").replace("?", l.toLowerCase()) })),
    spare: nais
      .flatMap((m) => (m.pack !== undefined ? [{ pack: m.pack.toUpperCase(), name: m.name }] : []))
      .filter((m) => !packs.some((l) => same(m.pack, l))),
    naiLaid: b.nai !== undefined,
    operators: contents.filter(([, m]) => m.reference === false && m.pack === undefined).map(([, m]) => m.name),
    content:
      alone ||
      contents.some(([, m]) => m.reference === true) ||
      contents.filter(([, m]) => m.reference === undefined).length === 1,
    others,
    whole,
    ...(names.length > 0 ? { missing } : {}),
    files,
  };
}

/** Whether the loose files hold the tested variant whole: its language pack, its content and its NAI file. */
function referenceWhole(s: LooseSet): boolean {
  return s.language && s.content && s.nai;
}

/** Whether the loose files hold all a build takes: the phone's software and a whole variant (the tested one, or
 *  another, built as that variant); or each file of a package taken by its files' names. */
export function looseComplete(s: LooseSet): boolean {
  if (s.missing !== undefined) return s.missing.length === 0;
  return s.main !== null && (referenceWhole(s) || s.whole.length > 0);
}

/** What a build that lays a NAI file still lacks beside the phone's software: the NAI file of each language pack here,
 *  by its name, or the language pack of the NAI file here, or both. */
function naiNeeded(s: LooseSet): string[] {
  if (s.whole.length > 0 || referenceWhole(s)) return [];
  if (s.lacking.length > 0) return [s.lacking.map((l) => l.file).join(" or ")];
  if (s.spare.length > 0) return [`the language pack of variant ${s.spare.map((n) => n.pack).join(" or ")}`];
  return ["a language pack", "the NAI file of the same letters"];
}

/** What the NAI files say beside the row's words: whose the one given is, and what the variants not whole lack. */
function naiNotes(s: LooseSet): string {
  if (s.lacking.length === 0) return "";
  if (looseComplete(s)) return s.lacking.map((l) => ` Variant ${l.pack} also needs ${l.file}.`).join("");
  const packs = listed(s.lacking.map((l) => l.pack));
  const here = s.lacking.length === 1 ? `the language pack here is ${packs}` : `the language packs here are ${packs}`;
  return s.spare.map((n) => ` ${n.name} belongs to variant ${n.pack}, and ${here}.`).join("");
}

/** What an operator's content here says while the files are incomplete: why it completes no variant. */
function operatorNote(s: LooseSet): string {
  if (s.operators.length === 0) return "";
  const its =
    s.operators.length === 1
      ? "is an operator's: its name does not say which language pack it goes"
      : "are operators': their names do not say which language packs they go";
  return ` ${listed(s.operators)} ${its} with.`;
}

/** The installer's row words for loose files, and the build's next step while they are incomplete. */
export function looseWords(s: LooseSet): { words: string; next: string | null } {
  if (s.missing !== undefined && s.missing.length > 0) {
    const list = listed(s.missing);
    return { words: `Still needed: ${list}, or the installer.`, next: `Add ${list} to build` };
  }
  if (s.missing !== undefined && s.whole.length === 0) return { words: "All files here.", next: null };
  if (looseComplete(s) && referenceWhole(s)) return { words: `All files here.${naiNotes(s)}`, next: null };
  // another variant whole, the tested one not: built as that variant
  if (looseComplete(s)) {
    return { words: `Builds variant ${listed(s.whole)} (untested variant).${naiNotes(s)}`, next: null };
  }
  if (s.naiLaid) {
    const software = s.main === null ? ["the phone's software (its main flash file)"] : [];
    const list = listed([...software, ...naiNeeded(s)]);
    return { words: `Still needed: ${list}, or the installer.${naiNotes(s)}`, next: `Add ${list} to build` };
  }
  const needed = [
    s.main === null ? "the phone's software (its main flash file)" : null,
    s.whole.length > 0 || s.language ? null : "a language pack",
    s.whole.length > 0 || s.content ? null : "a content pack",
  ].filter((x): x is string => x !== null);
  const list = listed(needed);
  // another variant's language pack without its content: the note says which packs it waits for
  const lacking = s.others.filter((l) => !s.whole.includes(l));
  const which =
    s.whole.length === 0 && lacking.length > 0 ? ` of the tested variant, or that variant's content pack` : "";
  return { words: `Still needed: ${list}, or the installer.${operatorNote(s)}`, next: `Add ${list}${which} to build` };
}

/** What a file picker shows for each kind (loose files go by no one name: every file). */
export const ACCEPT: Record<FileRole, string> = {
  installer: ".exe",
  variant_installer: ".exe",
  loader_package: ".exe",
  product_file: ".pm",
  flash_file: "",
};

/** A kind a build takes beside its package: its line under the package's in *Accepted files* (`./packageForms.ts`). */
export const BESIDE: Partial<Record<FileRole, Record<FileNeed, string>>> = {
  variant_installer: {
    needed: "Its second installer, beside it: the tested variant is in that one.",
    optional: "Its second installer, beside it: the tested variant is in that one.",
  },
  loader_package: {
    needed: "Another phone's package, beside it, for the flash loader in it. Its name is under Versions.",
    optional: "Another phone's package, beside it, for the flash loader in it. Its name is under Versions.",
  },
  product_file: {
    needed: "Your product file (.pm), beside it.",
    optional: "If you have one, your own product file (.pm), beside it.",
  },
};

function givenFor(b: BuildSupport, role: FileRole, offered: readonly FirmwareFile[]): FirmwareFile | null {
  if (role === "loader_package") return offered.find((o) => (o.loader_of ?? []).includes(b.build)) ?? null;
  const of = offered.filter((o) => o.builds.includes(b.build));
  // an archive of both installers, or a package that holds the tested variant too, is its second one as well
  const both = (o: FirmwareFile) => o.role === "installer" && !(o.without_variant ?? []).includes(b.build);
  // a package of several versions may hold one of them without the phone's software: that one's second installer
  const second = (o: FirmwareFile) => (o.without_software ?? []).includes(b.build);
  if (role === "variant_installer") return of.find((o) => second(o) || o.role === role) ?? of.find(both) ?? null;
  return of.find((o) => o.role === role && !second(o)) ?? null;
}

/** The card's rows for build `b` with the files `offered`; the installer's row stands for loose files where there is no
 *  installer, a second installer's too. `chosen`: the variant the card builds, where its files name one. */
export function neededFiles(b: BuildSupport, offered: readonly FirmwareFile[], chosen?: VariantOffer): NeededFile[] {
  const set = givenFor(b, "installer", offered) ? null : looseSetOf(b, offered);
  // a variant the first installer holds itself is built without the second
  const first = chosen !== undefined && chosen.complete && !chosen.reference;
  const files = b.files.filter((f) => set === null || f.role !== "variant_installer");
  const two = b.files.some((f) => f.role === "variant_installer");
  return files.map((file) => {
    const need = file.role === "variant_installer" && first ? "optional" : needOf(file);
    const given = givenFor(b, file.role, offered);
    const loose = file.role === "installer" ? set : null;
    if (loose) {
      const done = looseComplete(loose);
      const { words, next } = looseWords(loose);
      return {
        file,
        state: done ? "added" : need,
        separate: false,
        words,
        add: null,
        given: loose.main ?? loose.files[0] ?? null,
        next,
      };
    }
    const state: FileState = given ? "added" : need;
    const says = two && file.role === "installer" ? FIRST_WORDS : ROW_WORDS[file.role];
    return {
      file,
      state,
      separate: isSeparate(file.role),
      words: says[state],
      add: says.add[need],
      given,
      next: null,
    };
  });
}

/** The product file among `offered` that build `b` leaves out: the phone is built from its package alone (its row of the
 *  table names none). Null: none is given, or the build takes one. */
export function leftOut(b: BuildSupport, offered: readonly FirmwareFile[]): FirmwareFile | null {
  if (b.files.some((f) => f.role === "product_file")) return null;
  return offered.find((f) => f.role === "product_file") ?? null;
}

/** The rows of the versions no build registers that the files `offered` name for model `product`, each once, in order:
 *  of one several files name, the row of a file with the phone's software before that of a second installer. */
export function unlistedOf(offered: readonly FirmwareFile[], product: string): BuildSupport[] {
  const out: BuildSupport[] = [];
  for (const m of offered.flatMap((f) => f.unlisted ?? [])) {
    if (m.product !== product) continue;
    for (const b of m.builds) {
      const at = out.findIndex((x) => x.build === b.build);
      const had = out[at];
      if (had === undefined) out.push(b);
      else if (b.files.length < had.files.length) out[at] = b;
    }
  }
  return out;
}

/** The files `offered` as build `b`'s card counts them: for an unregistered version (`b.trial` `not_tested`), a product
 *  file serving any registered build of its model (`model`) counts too, the build checking it, and so do a package with
 *  the flash loader one of them takes and a file with a modem's image of its phone. */
export function offeredFor(
  b: BuildSupport,
  offered: readonly FirmwareFile[],
  model: readonly string[],
): FirmwareFile[] {
  if (b.trial !== "not_tested") return [...offered];
  const serves = (builds: readonly string[] | undefined) =>
    builds !== undefined && !builds.includes(b.build) && builds.some((x) => model.includes(x));
  return offered.map((f) => {
    const product = f.role === "product_file" && serves(f.builds) ? { ...f, builds: [...f.builds, b.build] } : f;
    const loads = serves(f.loader_of) ? { ...product, loader_of: [...(f.loader_of ?? []), b.build] } : product;
    return serves(f.modem_of) ? withModem(loads, b.build) : loads;
  });
}

/** The file `f`, its modem's image counted for the build `build` too. */
function withModem(f: FirmwareFile, build: string): FirmwareFile {
  const more = (builds: string[]) => (builds.includes(build) ? builds : [...builds, build]);
  return {
    ...f,
    builds: more(f.builds),
    members: (f.members ?? []).map((m) => (m.kind === "main_image" ? { ...m, builds: more(m.builds) } : m)),
  };
}

/** The files of `offered` that build `build` is made from, or its variants read from: those that serve it or hold its
 *  flash loader, and where no build registers it those that serve any version of its phone (`offeredFor`). */
export function servingFiles(
  build: string,
  offered: readonly FirmwareFile[],
  models: readonly ModelSupport[],
): FirmwareFile[] {
  const model = offered.flatMap((f) => f.unlisted ?? []).find((m) => m.builds.some((b) => b.build === build));
  const row = model?.builds.find((b) => b.build === build);
  const related = models.find((m) => m.product === model?.product)?.builds.map((b) => b.build) ?? [];
  const all = row ? offeredFor(row, offered, related) : offered;
  return all.filter((f) => f.builds.includes(build) || (f.loader_of ?? []).includes(build));
}

function listed(names: readonly string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1] ?? ""}`;
}

/** What the build still waits for, in the names of its files (`Add 6220.pm to build`), or what loose files still lack;
 *  null once it waits for none (the card's Build then). */
export function nextStep(rows: readonly NeededFile[]): string | null {
  const waiting = rows.filter((r) => r.state === "needed");
  const own = waiting.find((r) => r.next !== null)?.next;
  if (own) return own;
  const names = waiting.map((r) => r.file.name);
  return names.length === 0 ? null : `Add ${listed(names)} to build`;
}
