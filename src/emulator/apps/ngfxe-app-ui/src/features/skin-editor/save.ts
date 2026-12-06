// SPDX-License-Identifier: MPL-2.0
// Saving from the editor: whether *Save* is on and why not, the manifest text a save sends, and the save and the copy
// through the store (`Core.skinSave`, `Core.skinSaveCopy`), each with the new pictures and copies the skin lacks
// (`model/skin-edit/brought.ts`). A person's own skin is saved in place once changed with no check error; a built-in
// one is never changed: its *Save* is *Save a copy…*, and the editor goes on with the copy.

import type { SkinChecked, SkinPackage } from "@ngfxe/core";

import { broughtSince } from "../../model/skin-edit/brought";
import type { SkinDoc } from "../../model/skin-edit/document";
import { errorText } from "../../shared/lib/text";
import { useAppStore } from "../../store/context";
import { spokenWords } from "./findings";
import { docNow, handOver, useSessionStore, type SaveState, type SessionState } from "./session";

/** What an error's reason adds where the document has changed: the change is not lost meanwhile. */
export const KEPT_MEANWHILE = "kept as a draft meanwhile";

/** Why *Save* is off where nothing changed since the package was saved (its tooltip and its description). */
export const SAVE_NOTHING = "No changes to save.";

/** Why *Save* and *Save a copy…* are off while a save is under way. */
export const SAVING = "Saving…";

/** Whether *Save* is on, and why not: a sentence (its tooltip and its description). */
export interface SaveWhy {
  readonly on: boolean;
  readonly why: string;
}

/** The first error of a check, in its words as said (they are Save's reason, its description); none where it found
 *  none. */
export function firstError(c: SkinChecked | null): string | null {
  const words = c?.findings.find((f) => f.error)?.words;
  return words === undefined ? null : spokenWords(words);
}

/** Whether the document differs from the one last saved (an undo back to it: not). */
export function unsaved(s: Pick<SessionState, "history" | "saved">): boolean {
  return docNow(s) !== s.saved.doc;
}

/** Why the error `error` holds a save off: fix it first, and — the document changed — its change kept meanwhile. */
function fixFirst(error: string, changed: boolean): string {
  return changed ? `Fix this first: ${error}; ${KEPT_MEANWHILE}` : `Fix this first: ${error}`;
}

/** Whether *Save* is on (a built-in skin's *Save a copy…*), and why not: a save under way, nothing changed, or the
 *  check's first error. */
export function saveWhy(s: Pick<SessionState, "pkg" | "history" | "saved" | "save" | "checked">): SaveWhy {
  if (s.save.kind === "saving") return { on: false, why: SAVING };
  const changed = unsaved(s);
  if (!s.pkg.built_in && !changed) return { on: false, why: SAVE_NOTHING };
  const error = firstError(s.checked?.result ?? null);
  if (error !== null) return { on: false, why: fixFirst(error, changed) };
  return { on: true, why: "" };
}

/** Why *Save a copy…* is off (a save under way, or the check's first error), or null. */
export function copyWhy(s: Pick<SessionState, "history" | "saved" | "save" | "checked">): string | null {
  if (s.save.kind === "saving") return SAVING;
  const error = firstError(s.checked?.result ?? null);
  return error === null ? null : fixFirst(error, unsaved(s));
}

/** The manifest's text a save sends, at the version the core last saved, under `id` and `title` for a copy. */
export function manifestText(doc: SkinDoc, version: number, copy?: { id: string; title: string }): string {
  return JSON.stringify(
    copy === undefined ? { ...doc.manifest, version } : { ...doc.manifest, version, id: copy.id, title: copy.title },
  );
}

/** The last save's outcome in words, as the foot says it (the package's id `id`, a copy's where it was one); none
 *  before a save. */
export function saveLine(save: SaveState, id: string): string | null {
  switch (save.kind) {
    case "idle":
      return null;
    case "saving":
      return SAVING;
    case "saved":
      return save.copy
        ? `Saved as your copy ${id} (version ${String(save.version)}).`
        : `Saved: version ${String(save.version)}.`;
    case "refused":
      return `Not saved: ${save.words}`;
  }
}

/** The editor's saves: in place, or as a copy under `id` and `title` (the editor then goes on with the copy; a draft
 *  kept under another id is discarded). */
export function useSaves(): {
  save: () => Promise<void>;
  saveCopy: (id: string, title: string, replace: boolean) => Promise<string | null>;
} {
  const store = useAppStore();
  const session = useSessionStore();
  return {
    async save() {
      const s = session.getState();
      // (a built-in package is never saved in place: its Save is Save a copy…)
      if (s.pkg.built_in || !saveWhy(s).on) return;
      const doc = docNow(s);
      s.saving();
      try {
        const e = await store
          .getState()
          .saveSkin(s.pkg.id, manifestText(doc, s.saved.version), broughtSince(doc, s.saved.doc));
        session.getState().savedAs(doc, e.version ?? s.saved.version + 1);
      } catch (e) {
        session.getState().refused(errorText(e));
      }
    },
    async saveCopy(id, title, replace) {
      const s = session.getState();
      const doc = docNow(s);
      s.saving();
      try {
        const e = await store
          .getState()
          .saveSkinCopy(
            s.pkg,
            manifestText(doc, s.saved.version, { id, title }),
            replace,
            broughtSince(doc, s.saved.doc),
          );
        const copy: SkinPackage = { ...s.pkg, id, title, built_in: false };
        const before = session.getState();
        if (before.kept !== null && before.draft !== id) store.getState().discardSkinDraft(before.draft);
        session.getState().copied(copy, { ...doc, manifest: { ...doc.manifest, id, title, version: e.version ?? 1 } });
        // the editor opens again under the copy's id, and takes this session
        handOver(session);
        const st = store.getState();
        st.editSkin(id, st.editing?.door ?? "library");
        return null;
      } catch (e) {
        session.getState().refused(null);
        return errorText(e);
      }
    },
  };
}
