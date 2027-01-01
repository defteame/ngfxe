// SPDX-License-Identifier: MPL-2.0
// A build's card in words: the model's builds, the picker's files, what a build's end says of its image, the files a
// build takes beside its package, and the revisions it runs on.

import type { BuildSupport, CoreInfo, FileRole, Support, Trial } from "../../core/types";
import type { Where } from "./words";
import { isSeparate, needOf, type FileNeed } from "./packageFiles";
import { buildMark, NOT_TRIALLED } from "./variants";
import { takenEndings, type PackageForm } from "./packageForms";

const NONE_BUILDS: BuildSupport[] = [];

/** Whether the core's host builds flash images from firmware files (`build_images`): taken for granted until it has
 *  said what it can do. */
export function buildsHere(info: Pick<CoreInfo, "capabilities"> | null | undefined): boolean {
  return !info || info.capabilities.includes("build_images");
}

export function buildsOf(support: Support | null, product: string): BuildSupport[] {
  return support?.models.find((x) => x.product === product)?.builds ?? NONE_BUILDS;
}

/** What the picker shows where no one kind of file is asked for: the kinds a build takes and the archives people keep
 *  them in (a `.rar`, which a build does not open, says so on its row once picked); every file where a taken form has
 *  no one name (loose flash files). */
export function acceptAny(forms: readonly PackageForm[]): string {
  const taken = takenEndings(forms);
  return taken === "" ? "" : `${taken},.pm,.rar`;
}

/** What a build's end says of its image: identical to the tested image (the build's reference image, or the one it pins
 *  for the installer alone); built (another package's); another variant (`variant`, untested); the build's own mark, an
 *  untested version or not fully tested (`trial`, [`buildMark`]); and under it a product file's permanent memory (`from`:
 *  nothing said of the factory's own), or that the phone's first start is left to its person (`asks`), which the tested
 *  image has behind it. With nothing made, since the image here is already the one these files make (`kept`): that
 *  alone. */
export function keptWords(
  w: Where,
  reference: boolean,
  from: "product_file" | "installer" | undefined,
  variant?: string,
  trial?: Trial,
  kept = false,
  asks = false,
): [string, string | null] {
  const first = asks ? FIRST_START : null;
  if (kept) return ["Already up to date.", first];
  const own = buildMark(trial);
  const what =
    own !== null
      ? `Built ${w.onHere}, ${own.mark}.`
      : variant !== undefined
        ? `Built ${w.onHere}: ${variant}, ${NOT_TRIALLED}.`
        : reference
          ? "Built: identical to the tested image."
          : `Built ${w.onHere}.`;
  return [what, from === "product_file" ? "Its permanent memory is your product file's." : first];
}

/** What a build's end says of an image whose phone asks the questions of its first start. */
export const FIRST_START =
  "At its first start the phone asks you its own questions, such as the time. That start takes longer than with the " +
  "tested image.";

/** The kinds of file a model's builds take beside the package, each with whether a build waits for it (`needOf`; where
 *  versions differ, needed while any needs it). */
export function besideOf(builds: readonly BuildSupport[]): [FileRole, FileNeed][] {
  const out = new Map<FileRole, FileNeed>();
  for (const b of builds) {
    for (const f of b.files) {
      if (!isSeparate(f.role)) continue;
      const need = needOf(f);
      if (out.get(f.role) !== "needed") out.set(f.role, need);
    }
  }
  return [...out.entries()];
}

/** The die id a build writes (`ngfxe-catalogue`'s `ids::variant_die_id`; `readDieId` reads it): the build's, its
 *  variant's slug for a non-reference variant, `-bare` without a product file where the build takes one (a build whose
 *  row names none, the 6230's, is made from its installer under its own id). A kept image is known by it
 *  (`ImageCard.build`). */
export function dieIdOf(build: string, slug: string | null, productFile: boolean, takesProductFile = true): string {
  const own = slug !== null ? `${build}-${slug}` : build;
  return productFile || !takesProductFile ? own : `${own}-bare`;
}

/** The hardware revisions a build runs on, in words, where the model has more than one. */
export function revisionsText(support: Support | null, product: string, b: BuildSupport): string {
  const all = support?.models.find((x) => x.product === product)?.revisions ?? [];
  if (all.length <= 1) return "";
  return `runs on ${b.boards.map((board) => all.find((r) => r.board === board)?.name ?? board).join(", ")}`;
}
