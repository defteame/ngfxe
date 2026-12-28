// SPDX-License-Identifier: MPL-2.0
// Which skin a phone shows, and its presenter (`./photoPresenter.ts`, `./genericPresenter.ts`; the interface
// `./presenter.ts`): the one for its look and reference, which never fails; and the default picture look's front that
// Home's cards and the dialogs show (`defaultPhoto`).

import { kindOf, namesSkin, skinFor } from "@ngfxe/core";

import type { Face, Look, Skin, SkinRect, SkinView } from "../../core/types";
import { genericPresenter } from "./genericPresenter";
import { lookName } from "./looks";
import { photoPresenter, screenOf } from "./photoPresenter";
import type { Presenter } from "./presenter";

/** The picture presenter of the picture look `ref` names (`skinFor`), or null: the face has no picture look, or it
 *  cannot show the phone as it stands (no front in its first pose, no view of its main display). */
function photoPresenterFor(face: Face, ref: string): Presenter | null {
  const skin = skinFor(face, "photo", ref);
  return skin ? photoPresenter(face, skin) : null;
}

/** A skin's presenter where it can show the phone (a picture look with a front in its first pose and a view of its
 *  main display, or any Generic skin), else null. */
export function presenterOf(face: Face, skin: Skin): Presenter | null {
  return skin.kind === "picture" ? photoPresenter(face, skin) : genericPresenter(face, skin);
}

/**
 * What a phone shows for its look and its reference, and never fails: **(1)** the skin the reference names, where it is
 * of the look's kind and can show the phone; **(2)** another of the same package and kind; **(3)**, **(4)** the look's
 * first — the product's default, first of its kind in the face, then the others in the face's order; **(5)** Generic —
 * the face's built-in skin, else the page's own. The look decides the kind: a reference that names a skin of the other
 * kind (a phone given `--look drawn` alone before a look cleared the skin) is passed over, as it always was. `missing`:
 * where the reference names a skin of the look's kind the phone is not offered — not installed, or not one that can
 * show it — what the hint line says once ("Showing Phone photo — Blue: skin rh-37/red missing"); null
 * otherwise. The saved reference is not rewritten: a package installed again brings the choice back.
 */
export function shownSkin(face: Face, look: Look, ref: string): { presenter: Presenter; missing: string | null } {
  const kind = kindOf(look);
  const named = ref === "" ? undefined : face.skins.find((s) => namesSkin(s, ref));
  const own = named?.kind === kind ? presenterOf(face, named) : null;
  if (own) return { presenter: own, missing: null };
  const slash = ref.indexOf("/");
  const pkg = named?.package ?? (slash < 0 ? ref : ref.slice(0, slash));
  const candidates = [
    ...(ref === "" ? [] : face.skins.filter((s) => s.kind === kind && s.package === pkg && s !== named)),
    ...face.skins.filter((s) => s.kind === kind),
    ...face.skins.filter((s) => s.kind === "generic"),
  ];
  let presenter: Presenter | null = null;
  for (const s of candidates) {
    presenter = presenterOf(face, s);
    if (presenter) break;
  }
  presenter ??= genericPresenter(face, null);
  if (ref === "" || (named !== undefined && named.kind !== kind)) return { presenter, missing: null };
  const showing = presenter.skin ? lookName(presenter.skin, face.skins) : "Generic";
  const why = named === undefined ? "missing" : "doesn't fit";
  return { presenter, missing: `Showing ${showing}: skin ${ref} ${why}` };
}

/** The presenter a phone shows for its look and its reference (`shownSkin`'s). */
export function presenterFor(face: Face, look: Look, ref: string): Presenter {
  return shownSkin(face, look, ref).presenter;
}

/** The photo a phone shows by default, for the pictures beside the stage — the launcher's thumbnail, the About box's
 *  and the configuration's credit: the picture look `ref` names, its default view in the first pose and where that
 *  view draws the main display (a pose that shows another, a closed clamshell's: that one); null where none can be
 *  shown (the drawn phone is). */
export function defaultPhoto(face: Face, ref: string): { skin: Skin; view: SkinView; screen: SkinRect } | null {
  const p = photoPresenterFor(face, ref);
  const id = p?.shown(0)[0];
  const view = p?.skin?.views.find((v) => v.id === id);
  // its main display's place, else (a phone of several poses shown closed over it) its first display's
  const screen = view ? (screenOf(view)?.rect ?? view.screens[0]?.rect) : undefined;
  return p?.skin && view && screen ? { skin: p.skin, view, screen } : null;
}
