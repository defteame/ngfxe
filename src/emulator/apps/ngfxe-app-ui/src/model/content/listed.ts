// SPDX-License-Identifier: MPL-2.0
// Whether a program sent to the phone is among the phone's own: the PC doesn't see the questions its installer asks, so
// that list alone tells that it was installed. The Java apps are the listing's (`FilesView.apps`). A Symbian app leaves its
// installation file in `System\Install` of the drive it went to, which is what the phone's own *App. manager* lists.

import type { FilesView, ItemView } from "../../core/types";
import type { DriveLists } from "../files/drives";

/** A program the phone has. */
export interface Program {
  symbian: boolean;
  name: string;
  /** What tells it from the others, and from itself once it was installed again. */
  mark: string;
  /** The phone is still writing it. */
  writing: boolean;
}

const isSymbian = (name: string) => /\.sisx?$/i.test(name);
/** The folder of the installation files, on any drive. */
const INSTALL = /^system\/install$/i;

/** The programs a listing has, of the drives whose lists are read; null while the phone's files are not known. */
export function programs(view: FilesView | null, lists: DriveLists): Program[] | null {
  if (view?.state !== "ready" || (view.drives ?? []).some((d) => d.drive !== "built_in" && !lists[d.drive]))
    return null;
  const java = (view.apps ?? []).map((a) => ({
    symbian: false,
    name: a.name,
    mark: [a.id, a.crc, a.time ?? ""].join(" "),
    writing: a.marks.includes("being-written"),
  }));
  const symbian = (["phone", "card"] as const).flatMap((drive) =>
    (lists[drive]?.list.folders ?? [])
      .filter((f) => INSTALL.test(f.path.join("/")))
      .flatMap((f) => f.files)
      .filter((f) => isSymbian(f.name))
      .map((f) => ({
        symbian: true,
        name: f.name.replace(/\.sisx?$/i, ""),
        mark: [drive, f.name, f.crc, f.time ?? ""].join(" "),
        writing: false,
      })),
  );
  return [...java, ...symbian];
}

/** Whether the item is a Symbian app, not a Java one. */
const symbianItem = (i: ItemView) => i.files.some(isSymbian);

/** Which of the items that were sent the phone has now, each with its program: one it didn't have (`before`: the marks it
 *  had). By the name where it has it, else the only one of its kind that is waited for. */
export function arrived(
  items: readonly ItemView[],
  before: ReadonlySet<string>,
  now: readonly Program[],
): { item: number; mark: string }[] {
  const left = now.filter((p) => !p.writing && !before.has(p.mark));
  const take = (i: ItemView, is: (p: Program) => boolean) => {
    const k = left.findIndex((p) => p.symbian === symbianItem(i) && is(p));
    return k < 0 ? [] : left.splice(k, 1).map((p) => ({ item: i.id, mark: p.mark }));
  };
  const same = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base" }) === 0;
  const named = items.flatMap((i) => take(i, (p) => same(p.name, i.title)));
  const rest = items.filter((i) => !named.some((n) => n.item === i.id));
  const alone = rest.filter((i) => rest.every((r) => r === i || symbianItem(r) !== symbianItem(i)));
  return [...named, ...alone.flatMap((i) => take(i, () => true))];
}
