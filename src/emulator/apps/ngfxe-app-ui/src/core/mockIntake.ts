// SPDX-License-Identifier: MPL-2.0
// The demo core's import, judged as the core judges one (`ngfxe_app_shell::intake`): a would-be image is judged before
// it is imported, and one no phone can run is left out with why, in the core's words (`@ngfxe/core/intake-cases.json`,
// generated from the core's intake). The demo reads no real flash image: a file named as one (`FIRMWARE_EXTS`, or no
// extension) is taken as its phone's, whatever its size.

import { FIRMWARE_EXTS } from "@ngfxe/core";
import intake from "@ngfxe/core/intake-cases.json" with { type: "json" };

import { extOf } from "./files";

const ELSEWHERE: Readonly<Record<string, string>> = intake.elsewhere;

/** Why the demo's import leaves out file `name`, in the core's words; null for one it takes as its phone's image. */
export function leftOutWhy(name: string): string | null {
  const ext = extOf(name);
  if (ext === "" || FIRMWARE_EXTS.includes(ext)) return null;
  return ELSEWHERE[ext] ?? intake.not_an_image;
}
