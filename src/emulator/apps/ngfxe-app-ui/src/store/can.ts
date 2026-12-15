// SPDX-License-Identifier: MPL-2.0
// What the core's host has said it can do: the app offers a host's own service (its dialogs, its cameras, the DSP
// choice it keeps) because the host announced it (`ready`'s capabilities), never because of which host it is. A service
// not announced yet is not assumed (unlike `useCan`'s pickers, shown while the core starts).

import type { Capability, CoreInfo, Face, PhoneCard } from "../core/types";
import type { ContentState } from "./state";

/** Whether the core's host has said it can do `cap` (false until it has). */
export function hostCan(s: { info: CoreInfo | null }, cap: Capability): boolean {
  return s.info?.capabilities.includes(cap) === true;
}

/** *Export flash image*'s words: the host's picker asks where the file goes, and they say so. */
export function exportImageWords(s: { info: CoreInfo | null }): string {
  return hostCan(s, "host_files") ? "Export flash image…" : "Export flash image";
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
