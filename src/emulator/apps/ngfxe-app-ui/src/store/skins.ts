// SPDX-License-Identifier: MPL-2.0

// The person's skins (the Skins page): what the core last said of them (the built-in packages, the person's own, the
// drafts, the bytes they take) and the page's actions, each a command to the core (`@ngfxe/core`'s `skin_*`), which
// reads, checks and writes every package; the page never parses, checks or writes one. A running phone's skins follow
// the library (the core fits its face again after each change), so its picker offers what the library holds. The
// editor's door (`editSkin`: what is open, from which door, in the UI slice's `editing`), the package it opens
// (`openSkinPackage`: its manifest's text and pictures, read by the editor's session), the core's check of what the
// editor holds (`checkSkin`), its saves (`saveSkin` in place, `saveSkinCopy` as a copy of the person's own: the core
// checks and writes the package, refusing in its words), and its drafts (`keepSkinDraft`, `readSkinDraft`;
// `skinKeeping` while a keep is pending, `skinKept` once the way back kept one). A package of a model the page offers
// apart (a family's, `../core/family.ts`) is edited on its family's module, which knows the phone.

import type { StoreApi } from "zustand/vanilla";

import type { SkinPackage } from "@ngfxe/core";

import type { Core } from "../core/types";
import { familyOfferedFor } from "../model/library/families";
import { newSkin, newSkinId } from "../model/skin/newSkin";
import { errorText } from "../shared/lib/text";
import type { AppState, SkinLibraryView, SkinsSlice } from "./state";

/** How long the editor's check waits for a module being loaded (a family's, or the DSP's) before it asks, ms. */
const MODULE_WAIT_MS = 60_000;

export function skinsSlice(
  core: Pick<
    Core,
    | "on"
    | "skinList"
    | "skinPictureUrl"
    | "skinExport"
    | "skinDuplicate"
    | "skinRename"
    | "skinDiscardDraft"
    | "skinKeepDraft"
    | "skinReadDraft"
    | "skinOpen"
    | "skinCheck"
    | "skinSave"
    | "skinSaveCopy"
    | "skinNew"
    | "remove"
    | "families"
  >,
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
): SkinsSlice {
  core.on("skins", (l: SkinLibraryView) => {
    const phone = get().phone;
    // the running phone's skins fitted again to the library: its picker offers what it holds now
    if (phone !== null && l.running != null) {
      set({ skins: l, phone: { ...phone, face: { ...phone.face, skins: l.running } } });
    } else {
      set({ skins: l });
    }
  });
  /** A save's answer: saved, or its refusal kept for the dialog that asked. */
  const answered = (id: string, e: { error?: string | null; mine?: boolean }): boolean => {
    if (e.error == null) {
      set({ skinRefusal: null });
      return true;
    }
    set({ skinRefusal: { id, words: e.error, mine: e.mine === true } });
    return false;
  };
  return {
    skins: null,
    skinRefusal: null,
    skinKeeping: false,
    skinKept: null,

    openSkins() {
      set({ route: "skins", sheet: null, ask: null, flow: { ...get().flow, configuring: false } });
      core.skinList();
    },
    refreshSkins() {
      core.skinList();
    },
    skinPicture(pkg, file) {
      return core.skinPictureUrl(pkg, file);
    },
    exportSkin(pkg) {
      core.skinExport(pkg);
    },
    async duplicateSkin(from: SkinPackage, id, title, replace = false) {
      return answered(id, await core.skinDuplicate(from, id, title, replace));
    },
    async newSkin(n) {
      // its id from its name, none the library or a draft has
      const l = get().skins;
      const taken = [...(l?.packages ?? []).map((p) => p.id), ...(l?.drafts ?? []).map((d) => d.id)];
      const made = newSkin(n, newSkinId(n.title, taken));
      const files = made.files.map((f) => ({ name: f.name, file: new Blob([f.bytes as BlobPart]) }));
      try {
        await core.skinNew(made.manifest, files);
      } catch (e) {
        return errorText(e);
      }
      get().editSkin(made.id, "library");
      return null;
    },
    async renameSkin(id, title) {
      return answered(id, await core.skinRename(id, title));
    },
    deleteSkin(id) {
      core.remove(`skin:${id}`);
    },
    discardSkinDraft(id) {
      core.skinDiscardDraft(id);
    },
    keepSkinDraft(id, draft) {
      return core.skinKeepDraft(id, draft);
    },
    readSkinDraft(id) {
      return core.skinReadDraft(id);
    },
    setSkinKeeping(skinKeeping) {
      set({ skinKeeping });
    },
    clearSkinRefusal() {
      set({ skinRefusal: null });
    },
    openSkinPackage(pkg) {
      return core.skinOpen(pkg);
    },
    async checkSkin(manifest) {
      // a module being loaded (the family's, for a package of its model: `editSkin`) first, so the core that answers
      // knows the phone the package fits
      const until = Date.now() + MODULE_WAIT_MS;
      while (get().dspBusy && Date.now() < until) await new Promise((ok) => setTimeout(ok, 50));
      return core.skinCheck(manifest);
    },
    saveSkin(id, manifest, more) {
      return core.skinSave(id, manifest, more);
    },
    saveSkinCopy(from, manifest, replace = false, more) {
      return core.skinSaveCopy(from, manifest, replace, more);
    },
    editSkin(pkg, door, draft) {
      set({
        editing: draft === undefined ? { package: pkg, door } : { package: pkg, door, draft },
        route: door === "library" ? "skin-editor" : get().route,
      });
      // a package of a model the page offers apart: its family's module, as the model's page loads it, so the
      // editor's check knows the phone (today's modules do not hold it); not while a phone runs
      const offered = core.families?.() ?? [];
      const fits = get().skins?.packages.find((p) => p.id === pkg)?.fits ?? [];
      const family = fits.map((d) => familyOfferedFor(d, offered)).find((f) => f !== null) ?? null;
      const s = get();
      if (family !== null && family !== s.family && !s.phone) void s.setFamily(family);
    },
    closeSkinEditor(kept) {
      const door = get().editing?.door;
      set({
        editing: null,
        route: door === "library" ? "skins" : get().route,
        ...(kept === undefined ? {} : { skinKept: { title: kept } }),
      });
    },
  };
}
