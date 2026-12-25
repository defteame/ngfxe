// SPDX-License-Identifier: MPL-2.0
// A phone's Java apps in its lists: a row an app in place of its files (its JAR, its descriptor and what it saved), which is
// chosen, saved and deleted as one. *All files* has the files as they are. A file an app is installed from (a `.jar` on
// the memory card, a `.sis`) is no app: it has its own name beside them.

import { kindWords } from "@ngfxe/preview";

import type { PhoneApp, PhoneFile } from "../../core/types";

/** A row of a list: a file, or an app made of some. */
export type Listed = PhoneFile & { app?: PhoneApp };

/** `files` with the phone's `apps` in place of theirs; an app is there while its first file is. */
export function withApps(files: readonly PhoneFile[], apps: readonly PhoneApp[]): Listed[] {
  const at = new Map(files.map((f) => [f.id, f]));
  const own = new Set(apps.flatMap((a) => a.files));
  return [
    ...files.filter((f) => f.group !== "apps" || !own.has(f.id)),
    ...apps.flatMap((app): Listed[] => {
      const first = at.get(app.id);
      if (first === undefined) return [];
      const { held: _, ...rest } = first;
      const { name, size, marks, crc, held } = app;
      return [{ ...rest, name, size, marks, crc, kind: "jar", ...(held === undefined ? {} : { held }), app }];
    }),
  ];
}

/** What a file an app is installed from is, beside the apps: `Java app installer`; null for any other file. */
export const installerWords = (x: Listed): string | null =>
  x.app === undefined && (x.kind === "jar" || x.kind === "sis") ? `${kindWords(x.kind)} installer` : null;

/** The files' ids that a save of `rows` takes. */
export const idsOf = (rows: readonly Listed[]): string[] => rows.flatMap((x) => x.app?.files ?? [x.id]);

/** The files a row is of: itself, or an app's own among `files`. */
export const filesOf = (x: Listed, files: readonly PhoneFile[]): PhoneFile[] => {
  const own = x.app?.files;
  return own === undefined ? [x] : files.filter((f) => own.includes(f.id));
};

/** What a search looks in: a file's name, an app's and its maker's. */
export const searchedIn = (x: Listed): string => [x.name ?? "", x.app?.vendor ?? ""].join(" ");

/** Whether the phone deletes `app` in its own menu alone: one among its games or applications (its e-mail program is in
 *  neither), of a phone that keeps a list of its apps, none of which can be deleted over its cable. */
export function inItsMenuAlone(apps: readonly PhoneApp[], app: PhoneApp): boolean {
  return app.kind !== undefined && !app.marks.includes("being-written") && apps.every((a) => a.held === undefined);
}
