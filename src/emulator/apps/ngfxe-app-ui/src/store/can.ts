// SPDX-License-Identifier: MPL-2.0
// What the core's host has said it can do: the app offers a host's own service (its dialogs, its cameras, the DSP
// choice it keeps) because the host announced it (`ready`'s capabilities), never because of which host it is. A service
// not announced yet is not assumed (unlike `useCan`'s pickers, shown while the core starts).

import type { Capability, CoreInfo, Face, PhoneCard } from "../core/types";

/** Whether the core's host has said it can do `cap` (false until it has). */
export function hostCan(s: { info: CoreInfo | null }, cap: Capability): boolean {
  return s.info?.capabilities.includes(cap) === true;
}

/** *Export flash image*'s words: the host's picker asks where the file goes, and they say so. */
export function exportImageWords(s: { info: CoreInfo | null }): string {
  return hostCan(s, "host_files") ? "Export flash image…" : "Export flash image";
}

/** Whether the running phone's own files can be read: the host reads them, and this phone's build says how. */
export function runningFiles(s: { info: CoreInfo | null; phone: { face: Pick<Face, "files"> } | null }): boolean {
  return s.phone?.face.files === true && hostCan(s, "phone_files");
}

/** Whether a stopped phone's own files can be read. */
export function cardFiles(s: { info: CoreInfo | null }, card: Pick<PhoneCard, "files">): boolean {
  return card.files === true && hostCan(s, "phone_files");
}
