// SPDX-License-Identifier: MPL-2.0
// The forms a phone's firmware comes in, and which a build here takes: a typed list (each form's id, plain words, and
// where it is not taken what to do instead) that *New from firmware files* lays out (`Build.tsx`: *Accepted files*) and
// that words a not-taken file's row.
//
// Whether a form is taken, and its words, are the factory's: the core's table (`Support.forms`,
// `ngfxe_catalogue::support::FORMS`; a form is taken where a test builds the reference image from it byte for byte).
// `formsOf` reads it over this list by id, so a form the factory comes to take flips here with no word changed, and a
// form the table does not list is not taken. The words below stand in for an older table's. The page's own: the model
// tab a form belongs to, and a form's signature.

import type { FileKind, FormSupport } from "../../core/types";
import type { ModelView } from "./views";

/** A form a phone's firmware comes in, in the page's words. */
interface PackageFormWords {
  id: string;
  /** What it is, in plain words. */
  words: string;
  /** Its file endings (none: it has no one ending). */
  names: readonly string[];
  /** Where it is taken: what a build takes from it (null: `words` say it all). */
  holds: string | null;
  /** Where it is not taken: what to do instead (null: nothing to say). */
  instead: string | null;
  /** The model's other tab it belongs to: `instead` then ends in the tab's name, a link. */
  tab: ModelView | null;
  /** Its signature: a file's first bytes, where the page has the file. */
  magic: readonly number[] | null;
  /** Names its files go by in people's packages, as examples (the factory's table's; the stand-in names none). */
  examples: readonly string[];
}

/** A form with whether a build here takes it (`formsOf`). */
export interface PackageForm extends PackageFormWords {
  taken: boolean;
}

/** What an archive the factory opens holds for a build: the installer, or the unpacked files (said whole, since the
 *  unpacked files' line may come after it). */
const ARCHIVE_HOLDS = "of the installer or the unpacked files";

/** The forms, in the tab's order. */
export const FORM_WORDS: readonly PackageFormWords[] = [
  {
    id: "installer",
    words:
      "The data package installer (.exe), usually tens of MB. ngfxe never runs or installs it: it extracts the " +
      "file and takes only what it needs.",
    names: [".exe"],
    holds: null,
    instead: null,
    tab: null,
    magic: null,
    examples: [],
  },
  {
    id: "zip",
    words: "An archive",
    names: [".zip"],
    holds: ARCHIVE_HOLDS,
    instead: "take the installer out of it first",
    tab: null,
    magic: [0x50, 0x4b, 0x03, 0x04],
    examples: [],
  },
  {
    id: "7z",
    words: "An archive",
    names: [".7z"],
    holds: ARCHIVE_HOLDS,
    instead: "take the installer out of it first",
    tab: null,
    magic: [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c],
    examples: [],
  },
  {
    id: "folder-or-flash-files",
    words: "The unpacked files, or a folder of them.",
    names: [],
    holds: null,
    instead: "each is recognised, but the phone is built from the installer — add the installer",
    tab: null,
    magic: null,
    examples: [],
  },
  {
    id: "rar",
    words: "An archive",
    names: [".rar"],
    holds: ARCHIVE_HOLDS,
    instead: "take the installer out of it first",
    tab: null,
    magic: [0x52, 0x61, 0x72, 0x21, 0x1a, 0x07],
    examples: [],
  },
  {
    id: "update-package",
    words: "An update package",
    names: [],
    holds: null,
    instead: "add the full package",
    tab: null,
    magic: null,
    examples: [],
  },
  {
    id: "flash-image",
    words: "A flash image",
    names: [],
    holds: null,
    instead: "use",
    tab: "image",
    magic: null,
    examples: [],
  },
];

/** The forms with whether a build takes each, per the factory's table; a form it does not list is not taken. */
export function formsOf(table: readonly FormSupport[] | null | undefined): PackageForm[] {
  return FORM_WORDS.map((f) => {
    const t = table?.find((x) => x.id === f.id);
    // an older table carries no words (empty): the page's stand in
    const words = t !== undefined && t.words !== "";
    return {
      ...f,
      words: words ? t.words : f.words,
      names: words ? t.names : f.names,
      holds: words ? (t.holds ?? null) : f.holds,
      instead: words ? (t.instead ?? null) : f.instead,
      examples: words ? t.examples : f.examples,
      taken: t?.taken === true,
    };
  });
}

/** The form of a file whose kind a form names (`FirmwareFile.kind`: an update package, a whole memory image), else
 *  null. */
export function formOfKind(kind: FileKind | null | undefined, forms: readonly PackageForm[]): PackageForm | null {
  const id = kind === "update_package" ? "update-package" : kind === "flash_image" ? "flash-image" : null;
  return id === null ? null : (forms.find((f) => f.id === id) ?? null);
}

/** The most bytes of a file a signature needs. */
export const MAGIC_BYTES = 8;

/** A line of the forms: forms with the same words and note (an archive's), their endings together. */
interface FormLine {
  ids: string[];
  words: string;
  names: string[];
  /** What a build takes from it (forms taken), or what to do instead (not taken). */
  beside: string;
  tab: ModelView | null;
  /** Names its forms' files go by in people's packages, each once. */
  examples: string[];
}

/** The forms taken (or not), a line each; forms that say the same share a line. */
function linesOf(forms: readonly PackageForm[], taken: boolean): FormLine[] {
  const lines: FormLine[] = [];
  for (const f of forms) {
    if (f.taken !== taken) continue;
    const beside = (taken ? f.holds : f.instead) ?? "";
    const same = lines.find((l) => l.words === f.words && l.beside === beside && l.tab === f.tab);
    if (same) {
      same.ids.push(f.id);
      same.names.push(...f.names);
      same.examples.push(...f.examples.filter((e) => !same.examples.includes(e)));
    } else {
      lines.push({ ids: [f.id], words: f.words, names: [...f.names], beside, tab: f.tab, examples: [...f.examples] });
    }
  }
  return lines;
}

export function formsTaken(forms: readonly PackageForm[]): FormLine[] {
  return linesOf(forms, true);
}

export function formsNotTaken(forms: readonly PackageForm[]): FormLine[] {
  return linesOf(forms, false);
}

/** A form's or a line's name with its endings: `An archive (.zip, .7z)`. */
export function formName(f: { words: string; names: readonly string[] }): string {
  return f.names.length > 0 ? `${f.words} (${f.names.join(", ")})` : f.words;
}

/** A line of forms taken as the tab says it: its words where they say it all (the installer's), else its name and what
 *  a build takes from it. */
export function takenWords(l: FormLine): string {
  return l.beside === "" ? l.words : `${formName(l)} ${l.beside}.`;
}

/** The endings of the forms taken, for the package's picker (`.exe,.zip,.7z`). */
export function takenEndings(forms: readonly PackageForm[]): string {
  // a form with no one name (loose flash files) shows every file
  if (forms.some((f) => f.taken && f.names.length === 0)) return "";
  return forms
    .filter((f) => f.taken)
    .flatMap((f) => f.names)
    .join(",");
}

/** The form a file is of by its signature (never by name alone), or null. */
export function formOfBytes(head: Uint8Array, forms: readonly PackageForm[]): PackageForm | null {
  return (
    forms.find((f) => f.magic !== null && f.magic.length <= head.length && f.magic.every((b, i) => head[i] === b)) ??
    null
  );
}

/** A not-taken form's row words in place of "not a file of this build": what it is and what to do instead
 *  (`An archive (.rar): take the installer out of it first.`; a form of the other tab names it from `tabs`). */
export function notTakenWords(f: PackageForm, tabs?: Readonly<Record<ModelView, string>>): string {
  const tab = f.tab !== null && tabs !== undefined ? ` ${tabs[f.tab]}` : "";
  return `${formName(f)}: ${f.instead ?? ""}${tab}.`;
}
