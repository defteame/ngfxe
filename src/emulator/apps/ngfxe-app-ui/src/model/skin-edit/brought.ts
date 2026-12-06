// SPDX-License-Identifier: MPL-2.0
// What a save or a draft sends beside its manifest (`@ngfxe/core`'s `SkinSaveFiles`): the pictures and copies the skin
// lacks, as the core takes them: each new or replacing picture by name with its bytes (`files`), each copy by its new
// name and the file it copies (`copies`), so a look made like another or a duplicated view names no picture twice and
// its bytes travel once.
//
// **Only what the saved skin lacks**, measured against the last saved document: a picture added or replaced since (an
// object the saved document does not hold under that name), a copy made since. A save writes what it sends into the
// skin, so the next sends only what came after; a draft, read back as a step over the saved skin, sends what that step
// needs. **Only what the manifest names**: a picture or copy no view names is not sent, and a save leaves it out of the
// skin.

import type { SkinSaveFiles } from "@ngfxe/core";

import type { SkinDoc } from "./document";
import { filesNamed, MEDIA_TYPES } from "./pictures";

/** What a save or a draft of `doc` brings: its new pictures and its copies that `saved`, the document
 *  last saved, does not hold, each named by `doc`'s manifest; both lists in their files' order. */
export function broughtSince(
  doc: SkinDoc,
  saved: Pick<SkinDoc, "pictures" | "copies">,
): Required<Pick<SkinSaveFiles, "files" | "copies">> {
  const named = filesNamed(doc.manifest);
  const files = [...doc.pictures]
    .filter(([name, p]) => named.has(name) && saved.pictures.get(name) !== p)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([name, p]) => ({ name, file: new Blob([p.bytes as BlobPart], { type: MEDIA_TYPES[p.format] }) }));
  const copies = [...doc.copies]
    // a name holding new bytes is a picture, not a copy
    .filter(([name, from]) => named.has(name) && !doc.pictures.has(name) && saved.copies.get(name) !== from)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([name, from]) => ({ name, from }));
  return { files, copies };
}
