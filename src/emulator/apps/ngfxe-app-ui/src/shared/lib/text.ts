// SPDX-License-Identifier: MPL-2.0
// Small words of the page's own, each written once: what went wrong, as a thrown value says it.

export { asError, errorText, notJson } from "@ngfxe/host-web/text";

/** A program's text in the page's words: "—" for the ASCII " -- " the emulator writes between the parts of a title (a
 *  phone's, a skin package's) or of a fact (About's). */
export function dashes(text: string): string {
  return text.replaceAll(/ -- /g, " — ");
}

/** A program's words as a sentence under a field, as the page's own notes are: a full stop at their end where they
 *  have none (the core writes its refusals without one). */
export function sentence(text: string): string {
  const t = text.trimEnd();
  return t === "" || /[.!?…]$/.test(t) ? t : `${t}.`;
}

/** A path's last part, its file's name (either kind of slash: a page's path or this computer's). */
export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}
