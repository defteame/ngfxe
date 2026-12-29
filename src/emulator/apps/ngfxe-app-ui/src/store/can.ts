// SPDX-License-Identifier: MPL-2.0
// What the core's host has said it can do: the app offers a host's own service (its dialogs, its cameras, the DSP
// choice it keeps) because the host announced it (`ready`'s capabilities), never because of which host it is. A service
// not announced yet is not assumed (unlike `useCan`'s pickers, shown while the core starts).

import type { Capability, CoreInfo, Face, Library, PhoneCard, PhoneFolder } from "../core/types";
import { buildsHere } from "../model/library/builds";
import { isEarly } from "../model/library/families";
import { modelName } from "../model/library/models";
import type { ContentState } from "./state";

/** Whether the core's host has said it can do `cap` (false until it has). */
export function hostCan(s: { info: CoreInfo | null }, cap: Capability): boolean {
  return s.info?.capabilities.includes(cap) === true;
}

/** Whether what is saved asks where it goes: the host's own picker (`host_dialogs`), never a browser's download. */
export function asksWhere(s: { info: CoreInfo | null }): boolean {
  return hostCan(s, "host_dialogs");
}

/** Whether flash images are built here from firmware files (`build_images`); taken for granted until the core has said. */
export function buildsImages(s: { info: CoreInfo | null }): boolean {
  return buildsHere(s.info);
}

/** *Export flash image*'s words: the host's picker asks where the file goes, and they say so. */
export function exportImageWords(s: { info: CoreInfo | null }): string {
  return asksWhere(s) ? "Export flash image…" : "Export flash image";
}

/** Whether the running phone keeps files: one without a file system has its lists alone (its face's `abilities`). */
export function keepsFiles(s: { phone: { face: Pick<Face, "abilities"> } | null }): boolean {
  return s.phone?.face.abilities.files !== false;
}

/** Whether the running phone has *Phone content*: its own files can be read (the host reads them, and this phone's build
 *  says how), or it keeps none, and has its lists alone there. */
export function runningFiles(s: {
  info: CoreInfo | null;
  phone: { face: Pick<Face, "files" | "abilities"> } | null;
}): boolean {
  return (s.phone?.face.files === true || !keepsFiles(s)) && hostCan(s, "phone_files");
}

/** Whether content can be put on the running phone: the core installs it, and the phone takes some (its face's
 *  `abilities`). */
export function takesContent(s: {
  content: Pick<ContentState, "available">;
  phone: { face: Pick<Face, "abilities"> } | null;
}): boolean {
  return s.content.available && s.phone?.face.abilities.content === true;
}

/** Whether a stopped phone's own files can be read. */
export function cardFiles(s: { info: CoreInfo | null }, card: Pick<PhoneCard, "files">): boolean {
  return card.files === true && hostCan(s, "phone_files");
}

/** What says which phone runs, and what the library knows of the others. */
interface Phones {
  library: Pick<Library, "phones" | "panels"> | null;
  phone: { key: string; face: Face } | null;
}

/** The board of the phone `key` (`""`: the running one): a stopped phone's by its flash image; null where that is not
 *  here. */
export function faceOf(s: Phones, key: string): Face | null {
  if (key === "" || key === s.phone?.key) return s.phone?.face ?? null;
  const image = s.library?.phones.find((p) => p.key === key)?.image;
  return s.library?.panels.find(([k]) => k === image)?.[1].face ?? null;
}

/** Whether the phone `key` (`""`: the running one) keeps its contacts, messages, calendar and calls in its files, where they
 *  are read (`./kept.ts`): its files can be read, it has a slot for a card, and no link of its own reads them. */
export function keepsInFiles(s: Phones & { info: CoreInfo | null }, key = ""): boolean {
  const face = faceOf(s, key);
  return face?.files === true && face.card_slot === true && !face.abilities.folders && hostCan(s, "phone_files");
}

/** Whether the phone `key` (`""`: the running one) runs and shows its drives over a link of its: files are put onto them,
 *  its memory and its memory card, folders are made, and both are deleted, with the phone on. */
export function drivesReached(s: Phones, key = ""): boolean {
  const { phone } = s;
  return phone !== null && (key === "" || key === phone.key) && phone.face.abilities.drives === true;
}

/** The folders of the phone `key` (`""`: the running one) that are made and deleted over a link, with the phone on: all of a
 *  phone whose drives are reached; of one whose folders are, those of its own memory (its card is changed as a card reader
 *  does); none of a phone that does not run. */
export function foldersOver(s: Phones, key = ""): "all" | "own" | "none" {
  if (drivesReached(s, key)) return "all";
  const { phone } = s;
  return phone !== null && (key === "" || key === phone.key) && phone.face.abilities.folders ? "own" : "none";
}

/** Whether that is so of the folder `f`. */
export const isOver = (which: ReturnType<typeof foldersOver>, f: PhoneFolder): boolean =>
  which === "all" || (which === "own" && f.held.card !== true);

/** Whether files for the phone `key` (`""`: the running one) go on its memory card, wherever *Phone content* adds them, and
 *  are deleted there alone: no link of its own reaches its folders (one into its Inbox alone does not), or it does not
 *  run. */
export function addsByCard(s: Phones & { info: CoreInfo | null }, key = ""): boolean {
  return keepsInFiles(s, key) && !drivesReached(s, key);
}

/** Whether a memory card is in the phone `key` (`""`: the running one). */
export function cardIn(s: Phones, key: string): boolean {
  const at = key === "" ? s.phone?.key : key;
  return s.library?.phones.find((p) => p.key === at)?.card_slot?.card !== undefined;
}

/** What says which phone runs, and what it is. */
interface Running {
  library?: Library | null;
  phone: { key: string; face: Pick<Face, "send_ways" | "abilities"> } | null;
}

/** The running phone's model where it is still being brought up: what it does not have yet is said by this
 *  name. Null for every other phone. */
export function runningEarly(s: Running): string | null {
  const key = s.phone?.key;
  const card = key === undefined ? undefined : s.library?.phones.find((p) => p.key === key);
  return card !== undefined && isEarly(card.product) ? modelName(card.model, card.product) : null;
}

/** Whether content installs on the running phone: the core installs any, and one still being brought up has a way in
 *  (its face's ways; none until its links are). */
export function runningInstalls(s: Running & { content: { available: boolean } }): boolean {
  return runningEarly(s) === null ? takesContent(s) : s.content.available && (s.phone?.face.send_ways ?? []).length > 0;
}

/** Whether what a person installs on the running phone goes on its memory card: its files do, and no link of its own
 *  takes content. */
export function installsByCard(
  s: Running & Phones & { info: CoreInfo | null; content: { available: boolean } },
): boolean {
  return addsByCard(s) && !runningInstalls(s);
}
