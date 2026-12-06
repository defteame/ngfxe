// SPDX-License-Identifier: MPL-2.0
// A package opened for the editor (`Core.skinOpen`): the manifest's canonical text from the core (`skin_open`: the core
// is the only package reader), and where each picture loads from: a built-in package's beside the page
// (`skins/<package>/`, put there by `cargo xtask web`; the desktop app embeds the same), an imported one's from the
// core (`skin_file`, each checked against its manifest) as an object URL.

import { skinImageUrl } from "@ngfxe/core";
import type { SkinDoc, SkinDraftRead } from "@ngfxe/core";

import type { SkinDraftOpened, SkinOpened } from "./types";

/** Where each of a built-in package's files loads from, beside the page (`skins/<package>/<file>`), by its file. */
export function builtinPictures(
  id: string,
  files: readonly string[],
  base: string = document.baseURI,
): Readonly<Record<string, string>> {
  return Object.fromEntries(files.map((f) => [f, new URL(skinImageUrl({ package: id }, { file: f }), base).href]));
}

/** A package as the editor opens it: the core's answer (`doc`), and its pictures, beside the page for a built-in
 *  package, else each read from the core by `picture` (`skinFile`, as an object URL), those of a built-in package
 *  marked as the core marks them. Rejects with the words of a picture the core did not give. */
export async function openedOf(
  doc: Pick<SkinDoc, "package" | "manifest" | "files" | "builtin">,
  builtIn: boolean,
  picture: (file: string) => Promise<string>,
  base?: string,
): Promise<SkinOpened> {
  if (builtIn) {
    return { manifest: doc.manifest, pictures: builtinPictures(doc.package, doc.files, base), builtin: doc.builtin };
  }
  return { manifest: doc.manifest, pictures: await picturesOf(doc.files, picture), builtin: doc.builtin };
}

/** A draft as the editor reads it back: the core's answer (`doc`), and each of its new pictures read from the core by
 *  `picture` (`skinFile` of the draft, as an object URL). Rejects with the words of a picture the core did not give. */
export async function draftOpenedOf(
  doc: Pick<SkinDraftRead, "id" | "package" | "changed" | "manifest" | "editor" | "files" | "copies">,
  picture: (file: string) => Promise<string>,
): Promise<SkinDraftOpened> {
  return {
    id: doc.id,
    package: doc.package,
    changed: doc.changed,
    manifest: doc.manifest,
    editor: doc.editor ?? null,
    pictures: await picturesOf(doc.files, picture),
    copies: doc.copies ?? [],
  };
}

/** Each of `files` read by `picture`, by its name. Where one is refused, the object URLs already made are revoked and
 *  the first refusal thrown. */
async function picturesOf(
  files: readonly string[],
  picture: (file: string) => Promise<string>,
): Promise<Record<string, string>> {
  const read = await Promise.allSettled(files.map((f) => picture(f)));
  const refused = read.find((r) => r.status === "rejected");
  if (refused !== undefined) {
    for (const r of read) if (r.status === "fulfilled" && r.value.startsWith("blob:")) URL.revokeObjectURL(r.value);
    throw refused.reason;
  }
  const out: Record<string, string> = {};
  read.forEach((r, i) => {
    const file = files[i];
    if (r.status === "fulfilled" && file !== undefined) out[file] = r.value;
  });
  return out;
}
