// SPDX-License-Identifier: MPL-2.0
// Files in and out of the page. The page never reads a file: pickers and drops hand `File` handles to the core, each
// with its path relative to what was picked or dropped (a folder's files keep theirs: `dies/ab12-0100/r3/final.nor`,
// `phones/p/media/a.nor`). What the core makes for the person comes back as a download.
//
// - **Pickers**: hidden `<input type=file>` elements (images, several at once; a folder, `webkitdirectory`; an exported
//   instance's zip; a picture for the camera; a WAV for the microphone; a snapshot; content to install; a skin, a
//   `.ngfxe-skin` or its folder), opened by the page's code inside the person's click or key. Their ids are the test
//   drivers' (`#ngfxe_open`, `#ngfxe_folder`, `#ngfxe_install`, `#ngfxe_skin`, …).
// - **Drops**: `DataTransferItem.webkitGetAsEntry()` walks dropped folders; the entries are taken in the drop event
//   itself (its items are gone after it) and walked after.
// - **Downloads**: `@ngfxe/host-web/download`.

import { CONTENT_OFFERED } from "@ngfxe/core";

export { dropEntries, walkEntries } from "@ngfxe/core";

import type { ImportFile, ImportFor } from "./types";

/** A name's extension, lower case: after its last dot; "" for none, or where the only dot is the first character (the
 *  core's `content::ext_of`). */
export function extOf(name: string): string {
  const i = name.lastIndexOf(".");
  return i <= 0 ? "" : name.slice(i + 1).toLowerCase();
}

/** A picker the page opens: images (several), a folder, the camera's picture, a WAV, a snapshot, content to install, files
 *  for a phone's memory card (of any kind). */
export type PickWhat =
  "images" | "folder" | "instance" | "camera" | "mic" | "snapshot" | "content" | "card" | "skin" | "skin-folder";

/** Each picker: its element id, what its files are for, a folder picker, the types it offers. */
export const PICKERS: readonly {
  what: PickWhat;
  id: string;
  purpose: ImportFor;
  folder: boolean;
  accept: string;
}[] = [
  { what: "images", id: "ngfxe_open", purpose: "images", folder: false, accept: "" },
  { what: "folder", id: "ngfxe_folder", purpose: "images", folder: true, accept: "" },
  // an exported instance's zip (*Import phone instance…*): imported like any import, its one phone folder kept
  { what: "instance", id: "ngfxe_instance", purpose: "images", folder: false, accept: ".zip,application/zip" },
  {
    what: "camera",
    id: "ngfxe_camera",
    purpose: "camera",
    folder: false,
    accept: ".png,.jpg,.jpeg,.bmp,.ppm,image/png,image/jpeg,image/bmp",
  },
  { what: "mic", id: "ngfxe_mic", purpose: "mic", folder: false, accept: ".wav,audio/wav" },
  { what: "snapshot", id: "ngfxe_snapshot", purpose: "snapshot", folder: false, accept: ".snap" },
  // skins: a .ngfxe-skin (or a zip of a package), or a package's folder
  { what: "skin", id: "ngfxe_skin", purpose: "skins", folder: false, accept: ".ngfxe-skin,.zip" },
  { what: "skin-folder", id: "ngfxe_skin_folder", purpose: "skins", folder: true, accept: "" },
];

/** Content's picker (*Phone › Install content…*): its element id, and the types it offers, the core's
 *  (`CONTENT_OFFERED`, the native window's too: a JAR and its JAD, pictures, tones, an AMR recording, a card, a calendar
 *  entry). Any file may still be chosen. */
export const CONTENT_ACCEPT = CONTENT_OFFERED.map((e) => `.${e}`).join(",");
const CONTENT_PICKER = { id: "ngfxe_install", accept: CONTENT_ACCEPT } as const;
/** The memory card's: any file goes on it. */
const CARD_PICKER = { id: "ngfxe_card", accept: "" } as const;

/** A file's path relative to what was picked (a folder picker's `webkitRelativePath`), else its name. */
export function relPath(f: File): string {
  return f.webkitRelativePath || f.name;
}

/** The pickers, made once in the page's body. */
interface Pickers {
  pick(what: PickWhat): void;
  dispose(): void;
}

/** A hidden file input in the page's body, its files handed to `take` (the input emptied for the next pick). */
function fileInput(doc: Document, id: string, multiple: boolean, accept: string, take: (files: File[]) => void) {
  const input = doc.createElement("input");
  input.type = "file";
  input.id = id;
  input.multiple = multiple;
  if (accept !== "") input.accept = accept;
  input.hidden = true;
  input.tabIndex = -1;
  input.setAttribute("aria-hidden", "true");
  input.addEventListener("change", () => {
    const files = Array.from(input.files ?? []);
    input.value = "";
    if (files.length > 0) take(files);
  });
  doc.body.append(input);
  return input;
}

export function createPickers(
  doc: Document,
  onFiles: (files: ImportFile[], purpose: ImportFor) => void,
  onContent?: (files: File[]) => void,
): Pickers {
  const inputs = new Map<PickWhat, HTMLInputElement>();
  for (const p of PICKERS) {
    const input = fileInput(doc, p.id, p.purpose === "images" || p.purpose === "skins", p.accept, (files) => {
      onFiles(
        files.map((file) => ({ file, path: relPath(file) })),
        p.purpose,
      );
    });
    if (p.folder) input.setAttribute("webkitdirectory", "");
    inputs.set(p.what, input);
  }
  if (onContent) {
    inputs.set("content", fileInput(doc, CONTENT_PICKER.id, true, CONTENT_PICKER.accept, onContent));
    inputs.set("card", fileInput(doc, CARD_PICKER.id, true, CARD_PICKER.accept, onContent));
  }
  return {
    pick(what) {
      inputs.get(what)?.click();
    },
    dispose() {
      for (const i of inputs.values()) i.remove();
      inputs.clear();
    },
  };
}
