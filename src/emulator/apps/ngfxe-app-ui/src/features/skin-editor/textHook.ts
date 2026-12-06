// SPDX-License-Identifier: MPL-2.0
// The skin editor's document as text, for the test drivers (`window.__ngfxe.skinEditor.text()`, `../../app/page.ts`):
// the manifest as the canonical text a save would write (`../../model/skin-edit/canonical.ts`), as the editor shown
// holds it, so that a scene compares bytes (undo all and redo all) without saving. A module of its own, outside the
// editor's chunk: the page's hooks read it without loading the editor.

/** How the editor shown gives its text; none while no editor is shown. */
let textOf: (() => string) | null = null;

/** The editor shown gives its text by `f` (null: it is gone). */
export function setEditorText(f: (() => string) | null): void {
  textOf = f;
}

/** The text of the editor shown, or null where none is shown. */
export function editorText(): string | null {
  return textOf === null ? null : textOf();
}
