// SPDX-License-Identifier: MPL-2.0
// The phones whose files the browser deleted, as Chrome does when the disk is full: Home names them
// (`../features/home/GoneNote.tsx`) until the note is closed. The core cannot tell them: it lists the folders it finds.
//
// So the page notes the listed phones' names in its preferences (`localStorage`), which are not among the files such a
// browser deletes. A listing with none of the noted phones, whose folders are gone too (`../core/folders.ts`), is of a
// browser that deleted them: it deletes all of a site's files at once. A phone that a person deletes is forgotten before
// the core is asked to delete it, in this tab, so no other tab takes it for one. Where the preferences go with the files
// (a person clears the site's data), nothing is said.
//
// The browser deletes the files one after another. A listing meanwhile may find a phone's folder without its record: the
// core calls it by its folder then, and the note keeps the name it had.

import { getJson, setJson } from "@ngfxe/ui-kit/storage";

import type { Library } from "../core/types";
import type { Prefs } from "../model/privacy/seen";

/** The preference that notes the listed phones, and the names of those the browser deleted. */
export const PHONES_KEY = "ngfxe.phones";

interface Phone {
  key: string;
  name: string;
}

interface Noted {
  phones: Phone[];
  gone: string[];
}

const isPhone = (x: unknown): x is Phone =>
  typeof x === "object" &&
  x !== null &&
  "key" in x &&
  typeof x.key === "string" &&
  "name" in x &&
  typeof x.name === "string";

function notedIn(prefs: Prefs): Noted {
  const x = getJson(PHONES_KEY, prefs);
  const list = (name: string): unknown[] => {
    const v: unknown = typeof x === "object" && x !== null ? (x as Record<string, unknown>)[name] : null;
    return Array.isArray(v) ? v : [];
  };
  return {
    phones: list("phones").filter(isPhone),
    gone: list("gone").filter((n) => typeof n === "string"),
  };
}

/** Whether the core calls `p` by its folder, as it does a phone without a record (its key: `phone:<folder>`). */
const byFolder = (p: Phone): boolean => p.key === `phone:${p.name}`;

/** The note of the listed phones. */
export interface PhoneNotes {
  /** The library was listed. */
  listed(lib: Library): Promise<void>;
  /** A person deletes the phone `key`; none: every phone. */
  deleted(key?: string): void;
  /** Home's note was closed. */
  closed(): void;
}

/** The note kept in `prefs`; `foldersGone` looks at the browser's files, `say` gets the names of the phones it deleted
 *  whenever they may have changed. */
export function phoneNotes(
  prefs: Prefs,
  foldersGone: (keys: readonly string[]) => Promise<boolean>,
  say: (gone: string[]) => void,
): PhoneNotes {
  let turn = 0;
  const keep = (noted: Noted) => {
    setJson(PHONES_KEY, noted, prefs);
    say(noted.gone);
  };
  return {
    async listed(lib) {
      if (lib.busy) return;
      const mine = ++turn;
      const phones = lib.phones.map(({ key, name }) => ({ key, name }));
      const none = (noted: Noted) =>
        noted.phones.length > 0 && !noted.phones.some((n) => phones.some((p) => p.key === n.key));
      const before = notedIn(prefs);
      const lost = none(before);
      if (lost && !(await foldersGone(before.phones.map((p) => p.key)))) return;
      // a later listing says what there is
      if (mine !== turn) return;
      // read again: a phone may have been deleted meanwhile, or another tab may have noted the same
      const { phones: were, gone } = notedIn(prefs);
      const names = lost ? were.map((p) => p.name).filter((n) => !gone.includes(n)) : [];
      const named = phones.map((p) => (byFolder(p) ? (were.find((w) => w.key === p.key) ?? p) : p));
      keep({ phones: named, gone: [...gone, ...names] });
    },
    deleted(key) {
      const noted = notedIn(prefs);
      const phones = key === undefined ? [] : noted.phones.filter((p) => p.key !== key);
      if (phones.length < noted.phones.length) keep({ ...noted, phones });
    },
    closed() {
      keep({ ...notedIn(prefs), gone: [] });
    },
  };
}
