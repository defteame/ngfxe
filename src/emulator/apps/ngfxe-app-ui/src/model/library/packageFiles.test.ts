// SPDX-License-Identifier: MPL-2.0
// The files a build is made from (a build's rows: needed, optional or added, and the build button's note) and the forms
// firmware comes in (from the factory's table; a file's form by its signature, never by its name).

import { describe, expect, it } from "vitest";

import type { BuildSupport, FirmwareFile, FlashMember, ModelSupport, VariantOffer } from "../../core/types";
import { DEMO_SUPPORT, DEMO_UNLISTED } from "../../core/mock";
import {
  ACCEPT,
  BESIDE,
  FIRST_WORDS,
  isInstaller,
  isPackage,
  isSeparate,
  makesCard,
  leftOut,
  looseComplete,
  looseSetOf,
  looseWords,
  neededFiles,
  needOf,
  nextStep,
  offeredFor,
  ROW_WORDS,
  servingFiles,
  unlistedOf,
} from "./packageFiles";
import { VIEW_WORDS } from "./views";
import {
  FORM_WORDS,
  formName,
  formOfBytes,
  formOfKind,
  formsNotTaken,
  formsOf,
  formsTaken,
  MAGIC_BYTES,
  notTakenWords,
  takenEndings,
  takenWords,
} from "./packageForms";

/** The demo's first build: an installer and a product file. */
function demoBuild(): BuildSupport {
  const b = DEMO_SUPPORT.models[0]?.builds[0];
  if (!b) throw new Error("the demo's table has no build");
  return b;
}
const BUILD = demoBuild();
const INSTALLER: FirmwareFile = {
  path: "ab12_100.exe",
  name: "ab12_100.exe",
  size: 1,
  what: "the AB-12 data package installer, MCU 01.00",
  role: "installer",
  builds: ["ab12-0100"],
};
const PRODUCT: FirmwareFile = {
  path: "mine.pm",
  name: "mine.pm",
  size: 1,
  what: "the AB-12 Phoenix product file",
  role: "product_file",
  builds: ["ab12-0100", "ab12-0110"],
};

/** The build with its product file as the factory says it of a model it builds from the installer alone. */
function optional(b: BuildSupport): BuildSupport {
  return { ...b, files: b.files.map((f) => (f.role === "product_file" ? { ...f, optional: true } : f)) };
}

/** A table of a build's rows: each file's name, state and button. */
function rows(b: BuildSupport, offered: FirmwareFile[]) {
  return neededFiles(b, offered).map((r) => [r.file.name, r.state, r.words, r.add]);
}

describe("a build's files", () => {
  it("needs a file the table does not mark optional: the demo's V 01.10 runs without its product file", () => {
    const optionalOnes = DEMO_SUPPORT.models.flatMap((m) =>
      m.builds.flatMap((b) => b.files.filter((f) => needOf(f) === "optional").map((f) => `${b.build} ${f.role}`)),
    );
    expect(optionalOnes).toEqual(["ab12-0110 product_file"]);
    const pm = BUILD.files[1];
    if (!pm) throw new Error("the demo's build has no product file");
    expect(needOf({ ...pm, optional: true })).toBe("optional");
    expect(needOf({ ...pm, optional: false })).toBe("needed");
    expect(needOf(pm)).toBe("needed");
  });

  it("says of the product file, before any file is given, that it is separate — and the note is the next step", () => {
    const none = neededFiles(BUILD, []);
    expect(none.map((r) => r.state)).toEqual(["needed", "needed"]);
    expect(none.map((r) => r.separate)).toEqual([false, true]);
    expect(none[1]?.words).toBe("Needed to build: saved from a phone by service software.");
    // the installer's row: its name says it all
    expect(none[0]?.words).toBeNull();
    expect(nextStep(none)).toBe("Add ab12_100.exe and ab12.pm to build");
  });

  it("with the installer alone: the product file needed, where it comes from said, Add a product file…", () => {
    // the installer's row has no button: its card exists only while it is held
    expect(rows(BUILD, [INSTALLER])).toEqual([
      ["ab12_100.exe", "added", null, null],
      ["ab12.pm", "needed", "Needed to build: saved from a phone by service software.", "Add a product file…"],
    ]);
    expect(neededFiles(BUILD, []).map((r) => r.add)).toEqual([null, "Add a product file…"]);
    expect(nextStep(neededFiles(BUILD, [INSTALLER]))).toBe("Add ab12.pm to build");
  });

  it("with the product file alone: the installer needed", () => {
    const r = neededFiles(BUILD, [PRODUCT]);
    expect(r.map((x) => x.state)).toEqual(["needed", "added"]);
    expect(r[0]?.words).toBeNull();
    expect(r[1]?.words).toBe("Your product file: the phone starts from it.");
    // the file given by its own name, whatever its package's usual one
    expect(r[1]?.given?.name).toBe("mine.pm");
    expect(nextStep(r)).toBe("Add ab12_100.exe to build");
  });

  it("with both: nothing to wait for", () => {
    const r = neededFiles(BUILD, [INSTALLER, PRODUCT]);
    expect(r.map((x) => x.state)).toEqual(["added", "added"]);
    expect(nextStep(r)).toBeNull();
  });

  it("an optional product file is offered, not waited for: the build has no note with the installer alone", () => {
    const b = optional(BUILD);
    const r = neededFiles(b, [INSTALLER]);
    expect(r.map((x) => x.state)).toEqual(["added", "optional"]);
    expect(r[1]?.words).toBe("Optional.");
    expect(r[1]?.add).toBe("Add a product file…");
    expect(nextStep(r)).toBeNull();
    // still the installer's to add
    expect(nextStep(neededFiles(b, []))).toBe("Add ab12_100.exe to build");
    // and given, it is added as any is
    expect(neededFiles(b, [INSTALLER, PRODUCT]).map((x) => x.state)).toEqual(["added", "added"]);
    expect(neededFiles(b, [INSTALLER, PRODUCT])[1]?.words).toBe("Your product file: the phone starts from it.");
  });

  it("says the same of every model's files: the words are a kind's, never a model's", () => {
    const other: BuildSupport = {
      ...BUILD,
      build: "xy99-0300",
      files: [
        { role: "installer", name: "XY-99_DP.exe", what: "the XY-99 data package installer", format: "an installer" },
        { role: "product_file", name: "9900.pm", what: "the XY-99 Phoenix product file", format: "a product file" },
      ],
    };
    const r = neededFiles(other, []);
    expect(r[1]?.words).toBe(ROW_WORDS.product_file.needed);
    expect(nextStep(r)).toBe("Add XY-99_DP.exe and 9900.pm to build");
    // never the word "optional" while a build waits for the file, and no building without it (an only installer's row
    // says nothing beyond its name)
    expect(ROW_WORDS.installer.needed).toBeNull();
    for (const words of [
      FIRST_WORDS.needed ?? "",
      ROW_WORDS.variant_installer.needed ?? "",
      ROW_WORDS.loader_package.needed ?? "",
      ROW_WORDS.product_file.needed ?? "",
      BESIDE.product_file?.needed ?? "",
    ]) {
      expect(words).not.toMatch(/optional|without it|build without/i);
    }
  });

  it("knows which kinds come apart from the installer, and what a picker for each shows", () => {
    expect(isSeparate("installer")).toBe(false);
    expect(isSeparate("product_file")).toBe(true);
    expect(isSeparate("variant_installer")).toBe(true);
    expect(isSeparate("loader_package")).toBe(true);
    const kinds = ["installer", "variant_installer", "loader_package", "product_file", "flash_file"] as const;
    expect(kinds.filter(isInstaller)).toEqual(["installer", "variant_installer"]);
    expect(kinds.filter(isPackage)).toEqual(["installer", "variant_installer", "loader_package"]);
    expect(kinds.filter(makesCard)).toEqual(["installer", "variant_installer", "flash_file"]);
    expect(ACCEPT).toEqual({
      installer: ".exe",
      variant_installer: ".exe",
      loader_package: ".exe",
      product_file: ".pm",
      flash_file: "",
    });
    expect(BESIDE.product_file?.needed).toBe("Your product file (.pm), beside it.");
    expect(BESIDE.product_file?.optional).toBe("If you have one, your own product file (.pm), beside it.");
  });
});

describe("the forms a firmware comes in", () => {
  /** The forms as the factory's table says it takes them (the demo's table is shaped as the factory's). */
  const FORMS = formsOf(DEMO_SUPPORT.forms);

  it("takes what the factory's table says: the installer, an archive of it or of its files, its files loose", () => {
    expect(formsTaken(FORMS).map((l) => l.ids)).toEqual([
      ["installer"],
      ["zip", "7z", "rar"],
      ["folder-or-flash-files"],
    ]);
    const [installer, archive, loose] = formsTaken(FORMS);
    expect(installer && takenWords(installer)).toBe(
      "The data package installer (.exe), usually tens of MB. ngfxe never runs or installs it: it extracts the file " +
        "and takes only what it needs.",
    );
    expect(archive && takenWords(archive)).toBe("An archive (.zip, .7z, .rar) of the installer or the unpacked files.");
    expect(loose && takenWords(loose)).toBe("The unpacked files, or a folder of them.");
    // the installer's picker shows every file: a package's flash files go by no one name
    expect(takenEndings(FORMS)).toBe("");
    expect(takenEndings(formsOf(DEMO_SUPPORT.forms.filter((f) => f.id !== "folder-or-flash-files")))).toBe(
      ".exe,.zip,.7z,.rar",
    );
  });

  it("carries the table's examples of names to its lines, an archive's once each; the page's stand-in has none", () => {
    const table = DEMO_SUPPORT.forms.map((f) => ({
      ...f,
      words: f.id === "installer" ? "The installer" : f.id === "folder-or-flash-files" ? "The files" : "An archive",
      examples:
        f.id === "installer" ? ["ab12_dp_v1_0.exe"] : f.id === "zip" || f.id === "7z" ? ["ab12 package.zip"] : [],
    }));
    const [installer, archive, loose] = formsTaken(formsOf(table));
    expect(installer?.examples).toEqual(["ab12_dp_v1_0.exe"]);
    expect(archive?.examples).toEqual(["ab12 package.zip"]);
    expect(loose?.examples).toEqual([]);
    expect(formsTaken(FORMS).flatMap((l) => l.examples)).toEqual([]);
  });

  it("lists the forms not taken a line each, with what to do instead", () => {
    expect(formsNotTaken(FORMS).map((l) => [l.ids, `${formName(l)}: ${l.beside}`])).toEqual([
      [["update-package"], "An update package: add the full package"],
      [["flash-image"], "A flash image: use"],
    ]);
    // the whole image is the model's other tab's: its line ends in that tab's name, a link
    expect(formsNotTaken(FORMS).map((l) => l.tab)).toEqual([null, "image"]);
  });

  it("has every entry whole: an id of its own, its words, and what to do instead where it may not be taken", () => {
    expect(new Set(FORM_WORDS.map((f) => f.id)).size).toBe(FORM_WORDS.length);
    for (const f of FORM_WORDS) {
      expect(f.words.length).toBeGreaterThan(8);
      expect(f.instead === null).toBe(f.id === "installer");
    }
    // the factory's table lists each form the page words
    expect(DEMO_SUPPORT.forms.map((f) => f.id).sort()).toEqual(FORM_WORDS.map((f) => f.id).sort());
  });

  it("follows the factory's table: a form it does not list is not taken, and one it takes leaves the forms not taken", () => {
    expect(formsOf(null).some((f) => f.taken)).toBe(false);
    // the table before the archives were taken: an archive's three endings as one line not taken
    const before = formsOf([{ id: "installer", taken: true, words: "", names: [], examples: [] }]);
    expect(formsTaken(before).map((l) => l.ids)).toEqual([["installer"]]);
    expect(formsNotTaken(before).map((l) => formName(l))).toContain("An archive (.zip, .7z, .rar)");
    expect(takenEndings(before)).toBe(".exe");
    // an older table, before the .rar was taken: the one archive not taken says what to do instead
    const noRar = formsOf(DEMO_SUPPORT.forms.map((f) => (f.id === "rar" ? { ...f, taken: false } : f)));
    expect(noRar.filter((f) => !f.taken && f.magic !== null).map((f) => notTakenWords(f))).toEqual([
      "An archive (.rar): take the installer out of it first.",
    ]);
    // and now: every archive taken
    expect(FORMS.filter((f) => !f.taken && f.magic !== null)).toEqual([]);
  });

  it("tells a file's form by its first bytes — its signature — and never by its name", () => {
    const head = (bytes: number[]) => Uint8Array.from([...bytes, 0, 0, 0, 0, 0, 0, 0, 0]).subarray(0, MAGIC_BYTES);
    expect(formOfBytes(head([0x50, 0x4b, 0x03, 0x04]), FORMS)?.id).toBe("zip");
    expect(formOfBytes(head([0x52, 0x61, 0x72, 0x21, 0x1a, 0x07]), FORMS)?.id).toBe("rar");
    expect(formOfBytes(head([0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]), FORMS)?.id).toBe("7z");
    // a Windows program, a text file, nothing: no form told
    expect(formOfBytes(head([0x4d, 0x5a, 0x90, 0x00]), FORMS)).toBeNull();
    expect(formOfBytes(new TextEncoder().encode("a demo file\n"), FORMS)).toBeNull();
    expect(formOfBytes(new Uint8Array(0), FORMS)).toBeNull();
    expect(formOfBytes(Uint8Array.from([0x50, 0x4b]), FORMS)).toBeNull();
  });

  it("takes the factory's words where its table carries them, the page's for an older table", () => {
    const table = DEMO_SUPPORT.forms.map((f) =>
      f.id === "update-package"
        ? { ...f, words: "A package of packs alone", names: [".exe"], instead: "add the one with the phone's software" }
        : f,
    );
    const forms = formsOf(table);
    expect(formsNotTaken(forms).map((l) => `${formName(l)}: ${l.beside}`)).toContain(
      "A package of packs alone (.exe): add the one with the phone's software",
    );
    // no words in the table: the page's
    expect(formsOf(DEMO_SUPPORT.forms).find((f) => f.id === "update-package")?.words).toBe("An update package");
  });

  it("knows a file of a form not taken by what the factory says it is — its kind", () => {
    expect(formOfKind("update_package", FORMS)?.id).toBe("update-package");
    expect(formOfKind("flash_image", FORMS)?.id).toBe("flash-image");
    for (const k of ["installer", "archive", "product_file", "flash_file", "pack", "unknown", null, undefined] as const)
      expect(formOfKind(k, FORMS)).toBeNull();
    // a form of the model's other tab: its row names the tab
    const image = formOfKind("flash_image", FORMS);
    expect(image && notTakenWords(image, VIEW_WORDS)).toBe("A flash image: use New from flash image.");
  });
});

describe("a package's files given loose", () => {
  /** A file given loose, its members of the demo's V 01.10 (`ab12-0110`). */
  const loose = (name: string, members: NonNullable<FirmwareFile["members"]>): FirmwareFile => ({
    path: name,
    name,
    size: 1,
    what: "one of a package's files",
    role: "flash_file",
    builds: ["ab12-0110"],
    members,
  });
  const B = DEMO_SUPPORT.models[0]?.builds[1];
  if (!B) throw new Error("the demo's table has no second build");
  const MAIN = loose("ab1201.100", [{ kind: "main_image", name: "ab1201.100", builds: ["ab12-0110"] }]);
  const LANG = (pack: string, reference: boolean) =>
    loose(`ab12_01.10${pack}`, [
      { kind: "language_pack", name: `ab12_01.10${pack}`, builds: ["ab12-0110"], pack, reference },
    ]);
  const CONTENT = (pack: string | undefined, reference: boolean | undefined) =>
    loose(`c-${pack ?? "x"}`, [
      {
        kind: "content_pack",
        name: `c-${pack ?? "x"}`,
        builds: ["ab12-0110"],
        ...(pack !== undefined ? { pack } : {}),
        ...(reference !== undefined ? { reference } : {}),
      },
    ]);

  it("says what is there and what is still needed, as the factory builds it", () => {
    expect(looseSetOf(B, [])).toBeNull();
    // members of another build's are not this one's
    expect(looseSetOf(DEMO_SUPPORT.models[0]?.builds[0] ?? B, [MAIN])).toBeNull();
    const main = looseSetOf(B, [MAIN]);
    expect(main && looseWords(main)).toEqual({
      words: "Still needed: a language pack and a content pack, or the installer.",
      next: "Add a language pack and a content pack to build",
    });
    const packs = looseSetOf(B, [LANG("a", true), CONTENT("a", true)]);
    expect(packs && looseWords(packs).words).toBe(
      "Still needed: the phone's software (its main flash file), or the installer.",
    );
    // another variant whole (a .rar of 06.34's main image with pack E's packs): built as that variant
    const other = looseSetOf(B, [MAIN, LANG("e", false), CONTENT("e", false)]);
    expect([other?.others, other?.whole]).toEqual([["e"], ["e"]]);
    expect(other && looseComplete(other)).toBe(true);
    expect(other && looseWords(other)).toEqual({ words: "Builds variant e (untested variant).", next: null });
    // its language pack alone: its content, or the tested variant's packs, still needed
    const half = looseSetOf(B, [MAIN, LANG("e", false)]);
    expect(half && looseComplete(half)).toBe(false);
    expect(half && looseWords(half)).toEqual({
      words: "Still needed: a language pack and a content pack, or the installer.",
      next: "Add a language pack and a content pack of the tested variant, or that variant's content pack to build",
    });
    // another variant whole without the phone's software: that alone still needed
    const nomain = looseSetOf(B, [LANG("e", false), CONTENT("e", false)]);
    expect(nomain && looseWords(nomain).words).toBe(
      "Still needed: the phone's software (its main flash file), or the installer.",
    );
    const whole = looseSetOf(B, [MAIN, LANG("a", true), CONTENT("a", true)]);
    expect(whole && looseComplete(whole)).toBe(true);
    // a content whose name gives no id, the only one: taken (the factory's rule); two such: neither
    const unnamed = looseSetOf(B, [MAIN, LANG("a", true), CONTENT(undefined, undefined)]);
    expect(unnamed && looseComplete(unnamed)).toBe(true);
    const two = looseSetOf(B, [
      MAIN,
      LANG("a", true),
      CONTENT(undefined, undefined),
      loose("c-y", CONTENT(undefined, undefined).members ?? []),
    ]);
    expect(two && looseComplete(two)).toBe(false);
    // a build whose package has no content pack: the language pack is the variant, the content never asked for
    const early: BuildSupport = { ...B, no_content: true };
    const soft = looseSetOf(early, [MAIN]);
    expect(soft && looseWords(soft)).toEqual({
      words: "Still needed: a language pack, or the installer.",
      next: "Add a language pack to build",
    });
    const both = looseSetOf(early, [MAIN, LANG("a", true)]);
    expect(both && looseWords(both)).toEqual({ words: "All files here.", next: null });
    const another = looseSetOf(early, [MAIN, LANG("e", false)]);
    expect(another && looseWords(another)).toEqual({ words: "Builds variant e (untested variant).", next: null });
  });

  it("asks by its name for the NAI file of the language pack here, where the package lays one", () => {
    const b: BuildSupport = { ...B, no_content: true, nai: "ab120_nai1.10?" };
    const nai = (pack: string) =>
      loose(`ab120_nai1.10${pack.toLowerCase()}`, [
        {
          kind: "nai",
          name: `ab120_nai1.10${pack.toLowerCase()}`,
          builds: ["ab12-0110"],
          pack,
          reference: pack === "AA",
        },
      ]);
    const words = (files: FirmwareFile[]) => {
      const s = looseSetOf(b, files);
      return s && { complete: looseComplete(s), ...looseWords(s) };
    };
    // another variant's: both files named, before anything is built
    expect(words([MAIN, LANG("ED", false), nai("AD")])).toEqual({
      complete: false,
      words:
        "Still needed: ab120_nai1.10ed, or the installer. ab120_nai1.10ad belongs to variant AD, and the language " +
        "pack here is ED.",
      next: "Add ab120_nai1.10ed to build",
    });
    expect(words([MAIN, LANG("ed", false)])?.next).toBe("Add ab120_nai1.10ed to build");
    expect(words([MAIN, LANG("AA", true)])?.next).toBe("Add ab120_nai1.10aa to build");
    expect(words([MAIN])?.next).toBe("Add a language pack and the NAI file of the same letters to build");
    expect(words([MAIN, nai("AD")])?.next).toBe("Add the language pack of variant AD to build");
    expect(words([LANG("ED", false), nai("ED")])?.next).toBe("Add the phone's software (its main flash file) to build");
    // a variant whole, whatever its letters' case; another beside it says what it lacks
    expect(words([MAIN, LANG("ed", false), nai("ED")])).toEqual({
      complete: true,
      words: "Builds variant ed (untested variant).",
      next: null,
    });
    expect(words([MAIN, LANG("AA", true), LANG("ED", false), nai("ED")])).toEqual({
      complete: true,
      words: "Builds variant ED (untested variant). Variant AA also needs ab120_nai1.10aa.",
      next: null,
    });
    expect(words([MAIN, LANG("AA", true), LANG("ED", false), nai("AA")])).toEqual({
      complete: true,
      words: "All files here. Variant ED also needs ab120_nai1.10ed.",
      next: null,
    });
    expect(nextStep(neededFiles(b, [MAIN, LANG("ED", false), nai("AD")]))).toBe("Add ab120_nai1.10ed to build");
  });

  it("says why an operator's content completes no variant, and never pairs it with a language pack", () => {
    const some = looseSetOf(B, [MAIN, LANG("e", false), CONTENT(undefined, false)]);
    expect(some && looseComplete(some)).toBe(false);
    expect(some && looseWords(some).words).toBe(
      "Still needed: a language pack and a content pack, or the installer. c-x is an operator's: its name does not " +
        "say which language pack it goes with.",
    );
    // beside a variant that is whole it is not in the way
    const whole = looseSetOf(B, [MAIN, LANG("e", false), CONTENT("e", false), CONTENT(undefined, false)]);
    expect(whole && looseWords(whole).words).toBe("Builds variant e (untested variant).");
  });

  it("leaves a product file out where the phone is built from its package alone, and asks for none", () => {
    const alone: BuildSupport = { ...BUILD, files: BUILD.files.filter((f) => f.role === "installer") };
    const other: FirmwareFile = { ...PRODUCT, builds: ["ab12-0110"] };
    expect(leftOut(alone, [INSTALLER, other])).toBe(other);
    expect(nextStep(neededFiles(alone, [INSTALLER, other]))).toBeNull();
    expect(leftOut(alone, [INSTALLER])).toBeNull();
    expect(leftOut(BUILD, [INSTALLER, PRODUCT])).toBeNull();
  });

  it("stands for the installer in the build's rows: added once whole, else the next step its own", () => {
    const rows = neededFiles(B, [MAIN]);
    expect(rows.map((r) => [r.file.role, r.state, r.given?.name ?? null])).toEqual([
      ["installer", "needed", "ab1201.100"],
      ["product_file", "optional", null],
    ]);
    expect(nextStep(rows)).toBe("Add a language pack and a content pack to build");
    const whole = neededFiles(B, [MAIN, LANG("a", true), CONTENT("a", true)]);
    expect(whole.map((r) => r.state)).toEqual(["added", "optional"]);
    expect(nextStep(whole)).toBeNull();
    // an installer given is the installer's row, as before
    const exe: FirmwareFile = { ...MAIN, name: "x.exe", path: "x.exe", role: "installer", members: [] };
    expect(neededFiles(B, [exe, MAIN])[0]?.words).toBeNull();
  });
});

describe("a version whose tested variant is in a second installer", () => {
  const B: BuildSupport = {
    ...BUILD,
    files: [
      { role: "installer", name: "ab12_1.exe", what: "installer", format: "an installer" },
      { role: "variant_installer", name: "ab12_2.exe", what: "second installer", format: "an installer" },
    ],
  };
  const FIRST: FirmwareFile = { ...INSTALLER, name: "first.exe", path: "first.exe", without_variant: [B.build] };
  const SECOND: FirmwareFile = { ...INSTALLER, name: "second.exe", path: "second.exe", role: "variant_installer" };
  const offer = (reference: boolean, complete = true): VariantOffer => ({
    slug: "0100001",
    code: "0100001",
    codes: ["0100001"],
    groups: [],
    group: "Region A",
    letter: null,
    languages: [],
    reference,
    die: B.build,
    complete,
    kind: "standard",
  });
  const states = (given: readonly FirmwareFile[], chosen?: VariantOffer) =>
    neededFiles(B, given, chosen).map((r) => [r.state, r.given?.name ?? null]);

  it("waits for both, each row asking for its own by the package's usual name", () => {
    const first = neededFiles(B, [FIRST]);
    expect(first.map((r) => [r.state, r.words, r.add])).toEqual([
      ["added", null, "Add the installer…"],
      ["needed", "Needed to build: the tested variant is in this second installer.", "Add the second installer…"],
    ]);
    expect(nextStep(first)).toBe("Add ab12_2.exe to build");
    const second = neededFiles(B, [SECOND]);
    expect(second.map((r) => [r.state, r.words, r.add])).toEqual([
      ["needed", "Needed to build: the phone's software is in this installer.", "Add the installer…"],
      ["added", null, "Add the second installer…"],
    ]);
    expect(nextStep(second)).toBe("Add ab12_1.exe to build");
    expect(states([SECOND, FIRST])).toEqual([
      ["added", "first.exe"],
      ["added", "second.exe"],
    ]);
    expect(nextStep(neededFiles(B, [SECOND, FIRST]))).toBeNull();
  });

  it("is built from the first alone for a variant that one holds, the second still offered", () => {
    const rows = neededFiles(B, [FIRST], offer(false));
    expect(rows.map((r) => r.state)).toEqual(["added", "optional"]);
    expect(rows[1]?.words).toBe(ROW_WORDS.variant_installer.optional);
    expect(nextStep(rows)).toBeNull();
    // a variant it lacks a file of, or the tested one: the second needed
    expect(neededFiles(B, [FIRST], offer(false, false))[1]?.state).toBe("needed");
    expect(neededFiles(B, [FIRST], offer(true))[1]?.state).toBe("needed");
  });

  it("takes one file that holds both for both rows, and loose files for the two in one row", () => {
    const both: FirmwareFile = { ...FIRST, name: "both.zip", path: "both.zip", without_variant: [] };
    expect(states([both])).toEqual([
      ["added", "both.zip"],
      ["added", "both.zip"],
    ]);
    const loose: FirmwareFile = {
      ...INSTALLER,
      role: "flash_file",
      members: [{ kind: "main_image", name: "ab1201.100", builds: [B.build] }],
    };
    expect(neededFiles(B, [loose]).map((r) => [r.file.role, r.state])).toEqual([["installer", "needed"]]);
  });

  it("takes a package of several versions for the second installer of the one whose software it lacks", () => {
    const mixed: FirmwareFile = { ...FIRST, name: "mixed.exe", path: "mixed.exe", without_software: [B.build] };
    expect(states([mixed])).toEqual([
      ["needed", null],
      ["added", "mixed.exe"],
    ]);
    expect(nextStep(neededFiles(B, [mixed]))).toBe("Add ab12_1.exe to build");
    expect(states([mixed, { ...FIRST, without_variant: [] }])).toEqual([
      ["added", "first.exe"],
      ["added", "mixed.exe"],
    ]);
  });

  it("is said among the accepted files", () => {
    expect(BESIDE.variant_installer?.needed).toBe(
      "Its second installer, beside it: the tested variant is in that one.",
    );
  });
});

describe("a version whose package is taken by its files' names", () => {
  const B: BuildSupport = {
    ...BUILD,
    files: [
      { role: "installer", name: "ab12_1.exe", what: "installer", format: "an installer" },
      { role: "loader_package", name: "cd34_1.exe", what: "package of the Nokia 3400", format: "an installer" },
    ],
    package_files: ["AB12_1.001", "AB12n1.c01", "AB12n1.l01"],
  };
  const file = (name: string, kind: "main_image" | "package_file"): FirmwareFile => ({
    ...INSTALLER,
    name,
    path: name,
    role: "flash_file",
    members: [{ kind, name, builds: [B.build] }],
  });
  const MAIN = file("AB12_1.001", "main_image");
  const row = (given: readonly FirmwareFile[]) => neededFiles(B, given)[0];

  it("asks for each file that is not there by its name", () => {
    expect(row([MAIN])).toMatchObject({
      state: "needed",
      words: "Still needed: AB12n1.c01 and AB12n1.l01, or the installer.",
      given: { name: "AB12_1.001" },
    });
    expect(nextStep(neededFiles(B, [MAIN]))).toBe("Add AB12n1.c01 and AB12n1.l01 to build");
    // the software not among them, and nothing of another variant said
    expect(row([file("AB12n1.l01", "package_file")])?.words).toBe(
      "Still needed: AB12_1.001 and AB12n1.c01, or the installer.",
    );
  });

  it("has them all once each is there, by any spelling of its letters, loose or in a folder", () => {
    // the letters of a name as another system copied them
    const loose = [MAIN, file("ab12N1.C01", "package_file"), file("AB12N1.L01", "package_file")];
    expect(row(loose)).toMatchObject({ state: "added", words: "All files here.", next: null });
    const folder: FirmwareFile = {
      ...MAIN,
      name: "AB-12",
      path: "AB-12",
      members: loose.flatMap((f) => f.members ?? []),
      loader_of: [B.build],
    };
    expect(neededFiles(B, [folder]).map((r) => [r.state, r.given?.name])).toEqual([
      ["added", "AB-12"],
      ["added", "AB-12"],
    ]);
    expect(nextStep(neededFiles(B, [folder]))).toBeNull();
    // the other phone's package is still asked for where no file holds its flash loader
    expect(nextStep(neededFiles(B, loose))).toBe("Add cd34_1.exe to build");
  });
});

describe("a phone with an application engine, its files given loose", () => {
  const TESTED: BuildSupport = {
    ...BUILD,
    files: [{ role: "installer", name: "ab12_1.exe", what: "installer", format: "an installer" }],
    package_files: ["AB12_1.001", "AB12n1.c01", "AB12n1.l01", "AB12n1.u01"],
    engine: { modem: "AB12_1.001", core: "AB12n1.c01", variant: "AB12n1.l01", user_disk: "AB12n1.u01" },
  };
  const OTHER: BuildSupport = {
    ...TESTED,
    build: "ab12-v2.1.0",
    firmware: "V 02.01(00)",
    trial: "not_tested",
    package_files: [],
    engine: {
      modem: "the modem's software (like AB12_1.001)",
      core: "the phone's software (like AB12n1.c01)",
      variant: "a language file (like AB12n1.l01)",
      user_disk: "its user disk (like AB12n1.u01)",
    },
  };
  const file = (b: BuildSupport, name: string, kind: FlashMember["kind"], pack?: string): FirmwareFile => ({
    ...INSTALLER,
    name,
    path: name,
    role: "flash_file",
    builds: [b.build],
    members: [
      {
        kind,
        name,
        builds: [b.build],
        ...(pack !== undefined ? { pack, reference: pack === "01" } : {}),
      },
    ],
  });
  /** A modem's file, which says its phone and not the version it goes with. */
  const modem: FirmwareFile = {
    ...INSTALLER,
    name: "AB12_2.000",
    path: "AB12_2.000",
    role: "flash_file",
    builds: [],
    modem_of: [TESTED.build],
    members: [{ kind: "main_image", name: "AB12_2.000", builds: [] }],
  };
  const row = (b: BuildSupport, given: readonly FirmwareFile[]) =>
    neededFiles(b, offeredFor(b, given, [TESTED.build]))[0];
  const core = file(OTHER, "AB12n2.c01", "engine_core");
  const language = file(OTHER, "AB12n2.l16", "language_pack", "16");
  const disk = file(OTHER, "AB12n2.u16", "content_pack", "16");

  it("asks for each file by what it is, a language file's user disk by its name", () => {
    expect(row(OTHER, [core])).toMatchObject({
      state: "needed",
      words:
        "Still needed: the modem's software (like AB12_1.001), a language file (like AB12n1.l01) and its user disk " +
        "(like AB12n1.u01), or the installer.",
      given: { name: "AB12n2.c01" },
    });
    expect(row(OTHER, [core, modem, language])?.next).toBe("Add AB12n2.u16 to build");
  });

  it("is whole with one of each, the modem's file counted for a version no build registers", () => {
    expect(row(OTHER, [core, modem, language, disk])).toMatchObject({
      state: "added",
      words: "Builds variant 16 (untested variant).",
      next: null,
    });
    // never for the tested version, whose own modem's file is known
    const own = (name: string, kind: FlashMember["kind"]) =>
      file(TESTED, name, kind, /[lu]01$/.exec(name) ? "01" : undefined);
    const files = [
      own("AB12n1.c01", "engine_core"),
      own("AB12n1.l01", "language_pack"),
      own("AB12n1.u01", "content_pack"),
    ];
    expect(row(TESTED, [...files, modem])?.next).toBe("Add AB12_1.001 to build");
    expect(row(TESTED, [...files, own("AB12_1.001", "main_image")])).toMatchObject({
      state: "added",
      words: "All files here.",
    });
  });

  it("counts a file known by its name alone, and a flash loader of the phone's own", () => {
    const b: BuildSupport = {
      ...TESTED,
      engine: { modem: "AB12_1.001", core: "AB12n1.c01", variant: "AB12n1.v01", loader: "flash.adl" },
    };
    const files = ["ab12_1.001", "ab12n1.C01", "AB12N1.V01"].map((n) => file(b, n, "package_file"));
    expect(row(b, files)?.next).toBe("Add flash.adl to build");
    expect(row(b, [...files, file(b, "FLASH.ADL", "package_file")])?.words).toBe("All files here.");
    const loader: FirmwareFile = { ...file(TESTED, "flash.adl", "package_file"), loader_of: [TESTED.build] };
    const other: BuildSupport = {
      ...OTHER,
      engine: { ...b.engine, modem: "m", core: "c", variant: "v", loader: "flash.adl" },
    };
    expect(row(other, [core, modem, language])?.next).toBe("Add flash.adl to build");
    expect(row(other, [core, modem, language, loader])?.state).toBe("added");
  });

  it("takes the language files of a second installer beside them", () => {
    const second: FirmwareFile = {
      ...INSTALLER,
      name: "later.exe",
      path: "later.exe",
      role: "variant_installer",
      builds: [OTHER.build],
      without_software: [OTHER.build],
    };
    expect(row(OTHER, [second, core, modem])?.state).toBe("added");
    expect(row(OTHER, [second, core])?.next).toBe("Add the modem's software (like AB12_1.001) to build");
  });

  it("sends the files of the version built, its modem's file and its flash loader's package among them", () => {
    const row = { ...DEMO_SUPPORT.models[0], product: "AB-12", builds: [OTHER] } as ModelSupport;
    const models = [{ ...row, builds: [TESTED] }];
    const package_: FirmwareFile = {
      ...INSTALLER,
      name: "other.exe",
      path: "other.exe",
      role: "loader_package",
      builds: [TESTED.build],
      loader_of: [TESTED.build],
    };
    const given = [{ ...core, unlisted: [row] }, modem, language, disk, package_];
    expect(servingFiles(OTHER.build, given, models).map((f) => f.name)).toEqual(given.map((f) => f.name));
    expect(servingFiles(TESTED.build, given, models).map((f) => f.name)).toEqual(["other.exe"]);
  });
});

describe("a version whose flash loader is in another phone's package", () => {
  const B: BuildSupport = {
    ...BUILD,
    files: [
      { role: "installer", name: "ab12_1.exe", what: "installer", format: "an installer" },
      { role: "loader_package", name: "cd34_1.exe", what: "package of the Nokia 3400", format: "an installer" },
    ],
  };
  const OWN: FirmwareFile = { ...INSTALLER, name: "own.exe", path: "own.exe" };
  const OTHER: FirmwareFile = {
    ...INSTALLER,
    name: "other.exe",
    path: "other.exe",
    role: "loader_package",
    loader_of: [B.build],
  };
  const rows = (given: readonly FirmwareFile[]) => neededFiles(B, given);

  it("finds the loader of a version no build registers where a registered one of its model takes it", () => {
    const unlisted: BuildSupport = { ...B, build: "ab12-v9998", trial: "not_tested" };
    const own: FirmwareFile = { ...OWN, builds: [unlisted.build] };
    const given = offeredFor(unlisted, [own, OTHER], [B.build]);
    expect(neededFiles(unlisted, given).map((r) => [r.state, r.given?.name])).toEqual([
      ["added", "own.exe"],
      ["added", "other.exe"],
    ]);
    // another model's loader is none of its
    expect(nextStep(neededFiles(unlisted, offeredFor(unlisted, [own, OTHER], ["xy99-0100"])))).toBe(
      "Add cd34_1.exe to build",
    );
  });

  it("waits for that package too, asked for by its usual name", () => {
    expect(rows([OWN]).map((r) => [r.state, r.words, r.add])).toEqual([
      ["added", null, null],
      ["needed", "Needed to build: the phone's memory is written with the flash loader in it.", "Add this package…"],
    ]);
    expect(nextStep(rows([OWN]))).toBe("Add cd34_1.exe to build");
    expect(rows([OTHER, OWN]).map((r) => [r.state, r.given?.name, r.words])).toEqual([
      ["added", "own.exe", null],
      ["added", "other.exe", "Only its flash loader is used."],
    ]);
    expect(nextStep(rows([OTHER, OWN]))).toBeNull();
  });

  it("takes an archive of both for both rows", () => {
    const both: FirmwareFile = { ...OWN, name: "both.zip", path: "both.zip", loader_of: [B.build] };
    expect(rows([both]).map((r) => [r.state, r.given?.name])).toEqual([
      ["added", "both.zip"],
      ["added", "both.zip"],
    ]);
  });
});

describe("a version no build registers", () => {
  const exe: FirmwareFile = {
    path: "ab12_120.exe",
    name: "ab12_120.exe",
    size: 1,
    what: "a data package installer (AB-12 MCU 01.20, untested version)",
    role: "installer",
    builds: ["ab12-v0120"],
    unlisted: [DEMO_UNLISTED],
  };
  const pm: FirmwareFile = {
    path: "ab12.pm",
    name: "ab12.pm",
    size: 1,
    what: "the AB-12 Phoenix product file",
    role: "product_file",
    builds: ["ab12-0100", "ab12-0110"],
  };
  const related = (DEMO_SUPPORT.models[0]?.builds ?? []).map((b) => b.build);

  it("has its row from the file that names it, its model's alone, each once", () => {
    const rows = unlistedOf([exe, pm, { ...exe, path: "again.exe", name: "again.exe" }], "AB-12");
    expect(rows.map((b) => [b.build, b.firmware, b.trial])).toEqual([["ab12-v0120", "V 01.20", "not_tested"]]);
    expect(unlistedOf([exe], "CD-34")).toEqual([]);
  });

  it("counts its model's product file as its own, a registered build's files as given", () => {
    const [b] = unlistedOf([exe], "AB-12");
    if (!b) throw new Error("its row");
    const rows = neededFiles(b, offeredFor(b, [exe, pm], related));
    expect(rows.map((r) => [r.file.role, r.state])).toEqual([
      ["installer", "added"],
      ["product_file", "added"],
    ]);
    // without one, the build waits for nothing: its product file optional, as its row says
    expect(nextStep(neededFiles(b, offeredFor(b, [exe], related)))).toBeNull();
    // a product file of another model is not its
    const other = { ...pm, builds: ["cd34-0200"] };
    expect(offeredFor(b, [exe, other], related).find((f) => f.role === "product_file")?.builds).toEqual(["cd34-0200"]);
    // a registered build's files are as given
    const registered = DEMO_SUPPORT.models[0]?.builds[0];
    if (!registered) throw new Error("a registered build");
    expect(offeredFor(registered, [exe, pm], related)).toEqual([exe, pm]);
  });
});
