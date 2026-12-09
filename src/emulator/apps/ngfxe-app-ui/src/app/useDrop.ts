// SPDX-License-Identifier: MPL-2.0
// Files dragged over the page and dropped on it: what the drop will do, said while they are over it, and each file
// going by what it holds when dropped.

import { useEffect, useState } from "react";

import type { Core, PhoneFolder } from "../core/types";
import { dropEntries, walkEntries } from "../core/files";
import { guessDrag, planDrop } from "../model/input/dropRoute";

import { hostCan } from "../store/can";
import { dropWords, type DropWords } from "../store/content";
import { folderShown } from "../store/files";
import type { AppStore } from "../store/store";
import { isPackageFile, onlyPackageFile } from "../model/input/packageDrop";

/** Whether the open model's page builds from firmware files here (the host builds, and the table has a build of the
 *  model). */
function buildsHere(s: ReturnType<AppStore["getState"]>): boolean {
  return (
    hostCan(s, "build_images") && (s.support?.models.find((m) => m.product === s.flow.product)?.builds.length ?? 0) > 0
  );
}

function hasFiles(e: DragEvent): boolean {
  return e.dataTransfer?.types.includes("Files") === true;
}

/** Files dragged over the page: what the drop will do is said while they are over it (`dropWords`, from what the
 *  browser tells of them before the drop). Dropped anywhere, each goes by what it holds, not where it lands
 *  (`../model/input/dropRoute.ts`): content to the running phone's install queue, firmware (folders walked) to the list
 *  of phones. A host whose window takes the drop itself (the desktop's shell: the page sees no drag) says what the
 *  dragged files hold (the core's `drag`), and the same words show; it is told the folder of the phone's that Phone content
 *  shows, so that what is dropped goes there as it does here. */
export function useDrop(store: AppStore, core: Core): DropWords | null {
  const [over, setOver] = useState<DropWords | null>(null);
  useEffect(
    () =>
      core.on("drag", (guess) => {
        setOver(guess === null ? null : dropWords(store.getState(), guess, folderShown(store.getState())));
      }),
    [store, core],
  );
  useEffect(() => {
    let told: PhoneFolder | null = null;
    const tell = () => {
      const s = store.getState();
      const folder = hostCan(s, "host_dialogs") ? folderShown(s) : null;
      if (folder === told) return;
      told = folder;
      core.dropInto?.(folder);
    };
    tell();
    return store.subscribe(tell);
  }, [store, core]);
  useEffect(() => {
    let depth = 0;
    const words = (e: DragEvent) =>
      dropWords(store.getState(), guessDrag(e.dataTransfer), folderShown(store.getState()));
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      depth++;
      setOver(words(e));
    };
    const overIt = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    };
    const leave = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) setOver(null);
    };
    const drop = (e: DragEvent) => {
      depth = 0;
      setOver(null);
      const dt = e.dataTransfer;
      if (!dt || !hasFiles(e)) return;
      e.preventDefault();
      e.stopPropagation();
      // the entries are taken while the event lasts (its items are gone after it), then walked and read
      const { entries, loose } = dropEntries(dt);
      // on a model's page, which builds from your firmware, a firmware file goes to the build (never imported as an
      // image); elsewhere an installer or a product file goes to a build too, and its model's page shows it
      const s = store.getState();
      const here = s.route === "model" && !s.phone && buildsHere(s);
      if (here || (hostCan(s, "build_images") && !s.phone)) {
        const isPkg = here ? isPackageFile : onlyPackageFile;
        const pkg = entries.filter((e) => e.isFile && isPkg(e.name));
        const pkgLoose = loose.filter((f) => isPkg(f.path));
        if (pkg.length + pkgLoose.length > 0) {
          void walkEntries(pkg).then((walked) => {
            void store.getState().offerFiles([...walked, ...pkgLoose].map((f) => f.file));
          });
          const rest = entries.filter((e) => !pkg.includes(e));
          const restLoose = loose.filter((f) => !pkgLoose.includes(f));
          if (rest.length + restLoose.length > 0) {
            void planDrop(rest, restLoose).then((plan) => {
              store.getState().dropFiles(plan);
            });
          }
          return;
        }
      }
      void planDrop(entries, loose).then((plan) => {
        store.getState().dropFiles(plan);
      });
    };
    window.addEventListener("dragenter", enter, true);
    window.addEventListener("dragover", overIt, true);
    window.addEventListener("dragleave", leave, true);
    window.addEventListener("drop", drop, true);
    return () => {
      window.removeEventListener("dragenter", enter, true);
      window.removeEventListener("dragover", overIt, true);
      window.removeEventListener("dragleave", leave, true);
      window.removeEventListener("drop", drop, true);
    };
  }, [store]);
  return over;
}
