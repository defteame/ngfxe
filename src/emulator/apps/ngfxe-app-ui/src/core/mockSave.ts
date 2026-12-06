// SPDX-License-Identifier: MPL-2.0
// A skin saved with the files it sends, as the demo core keeps one (`Core.skinSave`, `Core.skinSaveCopy`, a draft's
// keep): the core's rule (`ngfxe_app_shell::skinedit::files_saved`) over the demo's pictures, each by its URL: a file
// sent replaces the skin's file of its name, a copy under a new name holds a file of either, a file the manifest no
// longer names is left out; refused in the core's words with nothing kept.

import type { Skin5Package, SkinSaveFiles } from "@ngfxe/core";

import { dataUrlOf } from "../shared/lib/dataUrl";

/** A manifest as an editor keeps it, which may lack what the format requires (the core's check says so, not this):
 *  what the demo reads of its files. */
interface Kept {
  looks?: {
    kind?: string;
    views?: { picture?: { file?: string; original?: { file?: string } } }[];
    model?: { file?: string };
  }[];
}

/** The files a manifest names, in its order, each once: each view's picture and its original, each model; and the
 *  originals among them. */
function filesOf(pkg: Skin5Package): { named: string[]; originals: Set<string> } {
  const named: string[] = [];
  const originals = new Set<string>();
  const add = (f: string | undefined) => {
    if (f !== undefined && !named.includes(f)) named.push(f);
  };
  for (const look of (pkg as Kept).looks ?? []) {
    if (look.kind === "picture") {
      for (const v of look.views ?? []) {
        add(v.picture?.file);
        add(v.picture?.original?.file);
        if (v.picture?.original?.file !== undefined) originals.add(v.picture.original.file);
      }
    } else if (look.kind === "model") {
      add(look.model?.file);
    }
  }
  return { named, originals };
}

/** The files a manifest names, in its order, each once: each view's picture and its original, each model. */
export function namedFiles(pkg: Skin5Package): string[] {
  return filesOf(pkg).named;
}

/** The files a page loads of a manifest: those it names but the originals. */
function shippedFiles(pkg: Skin5Package): string[] {
  const { named, originals } = filesOf(pkg);
  return named.filter((f) => !originals.has(f));
}

/** A file's media type by its name's extension. */
function mediaOf(name: string): string {
  const ext = name.slice(name.lastIndexOf(".") + 1).toLowerCase();
  if (ext === "svg") return "image/svg+xml";
  if (ext === "jpg" || ext === "jpeg") return "image/jpeg";
  if (ext === "glb") return "model/gltf-binary";
  return `image/${ext}`;
}

/** A file brought as the demo shows it: a data URL of its bytes, typed by its name. */
export function broughtUrl(name: string, file: Blob): Promise<string> {
  return dataUrlOf(new Blob([file], { type: mediaOf(name) }));
}

/** The pictures of the skin `id` saved with the manifest `pkg` and what the save sends (`more`), each by its URL,
 *  from those it had (`before`): the core's rule; or the core's words where it refuses. */
export async function savedPictures(
  id: string,
  pkg: Skin5Package,
  before: Readonly<Record<string, string>>,
  more: SkinSaveFiles,
): Promise<Record<string, string> | string> {
  const files = more.files ?? [];
  const copies = more.copies ?? [];
  const seen = new Set<string>();
  for (const n of [...files.map((f) => f.name), ...copies.map((c) => c.name)]) {
    if (seen.has(n)) return `\`${n}\` is brought twice: a file of a package has one name, and a name one file`;
    seen.add(n);
  }
  const out: Record<string, string> = { ...before };
  for (const f of files) out[f.name] = await broughtUrl(f.name, f.file);
  // each copy reads its file as the package and the brought files have it, before any copy is made and before what
  // the manifest no longer names is left out; onto a name the package has, in place of that file
  const read = { ...out };
  for (const c of copies) {
    const from = read[c.from];
    if (from === undefined)
      return `\`${c.name}\` is a copy of \`${c.from}\`, which neither \`${id}\` nor the save holds`;
    out[c.name] = from;
  }
  const named = namedFiles(pkg);
  const unnamed = [...seen].find((n) => !named.includes(n));
  if (unnamed !== undefined) return `\`${unnamed}\` is brought, but the manifest names no file \`${unnamed}\``;
  const missing = shippedFiles(pkg).find((n) => !(n in out));
  if (missing !== undefined) {
    return `\`${missing}\` is not in the package \`${id}\`: a picture is saved with the package that has it, or brought`;
  }
  return Object.fromEntries(Object.entries(out).filter(([n]) => named.includes(n)));
}
