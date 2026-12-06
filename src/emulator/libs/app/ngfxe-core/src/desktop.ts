// SPDX-License-Identifier: MPL-2.0
// The emulator's page in its desktop window (`docs/architecture/apps.md#the-desktop-app`): what the emulator's shell
// alone answers, beside what both programs' pages share (`@ngfxe/host-web/desktop`: the theme told to the shell, the
// web view's own menu and keys kept from it). In a browser, none of it.
//
// - **The monitor's density** (the emulator's shell alone): `monitorDpi` asks the raw DPI of the monitor the window is
//   on (`monitor_dpi`), which the phone's real size is laid out from; null in a browser, from a shell that does not
//   answer, or where the system does not know it.
// - **Where its data is** (the emulator's shell alone): `dataHome` asks where the program keeps what it writes
//   (`data_home`: a portable copy's folder beside the program, the user's folders, a folder its command line named),
//   and `keepData` changes a portable copy's setting for its next start (`data_home_keep`).

import { type Invoke, tauriInvoke } from "@ngfxe/host-web/desktop";
import { inDesktop } from "@ngfxe/host-web/transport";

/** The raw DPI of the monitor the window is on (module head), or null: not in a shell's web view, no answer, not known.
 *  `invoke`: the shell's IPC (tests give their own). */
export async function monitorDpi(invoke: Invoke = tauriInvoke): Promise<number | null> {
  if (!inDesktop()) return null;
  try {
    const dpi = await invoke("monitor_dpi", {});
    return typeof dpi === "number" && Number.isFinite(dpi) && dpi > 0 ? dpi : null;
  } catch {
    return null;
  }
}

/** Where the emulator's desktop app keeps its data (its shell's `data_home`): `place` — a folder its command line
 *  named (`given`), a portable copy's folder beside the program (`beside`), the user's folders (`user`), or the user's
 *  folders because a portable copy could not write its own (`unwritable`, `why` saying so) —, the data root's `folder`,
 *  whether the copy is `portable` (a `portable.txt` beside it), its setting now (`keep`) and the one its next start
 *  takes (`next`). */
export interface DataHome {
  place: "given" | "beside" | "user" | "unwritable";
  folder: string;
  portable: boolean;
  keep: "beside" | "user" | null;
  next: "beside" | "user" | null;
  why: string | null;
}

/** A shell's answer as a `DataHome`, or null when it is not one. */
export function asDataHome(v: unknown): DataHome | null {
  if (typeof v !== "object" || v === null) return null;
  const o = v as Record<string, unknown>;
  const keep = (k: unknown) => (k === "beside" || k === "user" ? k : null);
  if (
    (o.place !== "given" && o.place !== "beside" && o.place !== "user" && o.place !== "unwritable") ||
    typeof o.folder !== "string" ||
    typeof o.portable !== "boolean"
  )
    return null;
  return {
    place: o.place,
    folder: o.folder,
    portable: o.portable,
    keep: keep(o.keep),
    next: keep(o.next),
    why: typeof o.why === "string" ? o.why : null,
  };
}

/** Where the desktop app keeps its data (`data_home`), or null: not in a shell's web view, or a shell that does not
 *  answer (the firmware studio's). `invoke`: the shell's IPC (tests give their own). */
export async function dataHome(invoke: Invoke = tauriInvoke): Promise<DataHome | null> {
  if (!inDesktop()) return null;
  try {
    return asDataHome(await invoke("data_home", {}));
  } catch {
    return null;
  }
}

/** Changes a portable copy's setting from its next start (`data_home_keep`): its data beside the program or in the
 *  user's folders. Resolves with the shell's answer; throws the shell's words when it cannot (an installed copy, a
 *  marker it cannot write). */
export async function keepData(keep: "beside" | "user", invoke: Invoke = tauriInvoke): Promise<DataHome> {
  const r = asDataHome(await invoke("data_home_keep", { keep }));
  if (r === null) throw new Error("the desktop app did not say where it keeps its data");
  return r;
}
