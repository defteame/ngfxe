// SPDX-License-Identifier: MPL-2.0
// Where this browser has been shown the privacy notice, by version (`NOTICE_VERSION`), in its preferences
// (`localStorage`, guarded where it throws). Seen means shown:
// - on Home, whenever Home shows it;
// - in the phone's view, when its card was shown there (it never shows there again);
// - in Privacy's dialog, whenever it was opened.
//
// The phone's view shows the card once to a browser that has seen the notice nowhere (a person who reached a phone by a
// *Try it* link), and never again. A browser whose Home listed its models had the notice there first, so it counts as
// seen on Home. A later version is shown once more everywhere: the card once to a browser that saw an older one in its
// phone view alone.

import { NOTICE_VERSION } from "./notice";

export type SeenAt = "home" | "phone" | "dialog";

export interface Prefs {
  get(key: string): string | null;
  set(key: string, value: string): void;
}

/** The preference noting the notice seen at `at`, per version. */
export function seenKey(at: SeenAt, version: number = NOTICE_VERSION): string {
  return `ngfxe.privacy.v${String(version)}.${at}`;
}

/** Home's note that its gallery showed models (`Home.tsx`), written whenever it did, its notice first above them. */
export const HOME_BEFORE = "ngfxe.home.models";

/** Whether this browser was shown version `version` of the notice anywhere. */
export function seenAnywhere(prefs: Pick<Prefs, "get">, version: number = NOTICE_VERSION): boolean {
  if ((["home", "phone", "dialog"] as const).some((at) => prefs.get(seenKey(at, version)) !== null)) return true;
  // a browser whose Home listed its models had that version's notice above them
  return version >= 2 && prefs.get(HOME_BEFORE) !== null;
}

/** Notes the notice shown at `at`. */
export function noteSeen(prefs: Prefs, at: SeenAt, version: number = NOTICE_VERSION): void {
  if (prefs.get(seenKey(at, version)) === null) prefs.set(seenKey(at, version), "seen");
}

/** Whether the phone's view shows its card now (the notice seen nowhere yet); noted as seen there when it does. */
export function takeCard(prefs: Prefs, version: number = NOTICE_VERSION): boolean {
  if (seenAnywhere(prefs, version)) return false;
  noteSeen(prefs, "phone", version);
  return true;
}
