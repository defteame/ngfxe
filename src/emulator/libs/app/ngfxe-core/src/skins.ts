// SPDX-License-Identifier: MPL-2.0
// The phone skins for a page (`ngfxe.skin/5`: `docs/architecture/apps.md#phone-skins`). A face lists every look that
// fits its phone (`Face.skins`, the board's default picture look first, the built-in Generic skin `generic` among the
// generic ones), each with its package, id, kind and (for a picture look) views; `skinFor` picks one by the phone's look
// and its options' reference (`package/look`, or a package's id for its first look). Which views show, and how, is up
// to the page. A built-in package's pictures are beside the page: `cargo xtask web` copies the files the frontends load
// to `skins/<package>/` (a raster picture as a lossless WebP cutout with transparency, an SVG picture as its drawing),
// and `skinImageUrl` names one; of a look's front picture also the small copy its cards show (`skinCard`). An imported
// skin's pictures are in the core's storage: `NgfxeCore.skinFile` asks for one.

import type { SkinSaveFiles } from "./api.ts";
import type {
  Face,
  Look,
  Skin,
  SkinFileBytes,
  SkinFileCopy,
  SkinKind,
  SkinScreen,
  SkinView,
} from "./generated/protocol.ts";
import type { Skin5View } from "./generated/skin-5.ts";

/** A rectangle of a picture's pixels, `[x, y, w, h]` (the protocol's `SkinRect`). */
export type SkinRect = SkinScreen["rect"];

/** How a choice names a skin: `package/id` (the built-in Generic skin, whose package is empty: its id). */
export function skinRef(skin: Pick<Skin, "package" | "id">): string {
  return skin.package === "" ? skin.id : `${skin.package}/${skin.id}`;
}

/** The kind of skin a look shows (`photo`, the saved look's word for a picture look; `drawn`, for Generic). */
export function kindOf(look: Look): SkinKind {
  return look === "photo" ? "picture" : "generic";
}

/** The look a kind of skin is shown as (a model look, which no face carries, as Generic). */
export function lookOfKind(kind: SkinKind): Look {
  return kind === "picture" ? "photo" : "drawn";
}

/** Whether `ref` (an options' reference) names `skin`: as `package/skin`, or as its package's id (the package's first
 *  skin: the face lists a package's skins in their order). */
export function namesSkin(skin: Pick<Skin, "package" | "id">, ref: string): boolean {
  return ref !== "" && (skinRef(skin) === ref || skin.package === ref);
}

/** The skin a window shows for `look` and the reference `ref` (the phone's options): the skin `ref` names when the
 *  face has it in the look's kind, else that kind's first (the default); null when the face has none of that kind,
 *  and the window then shows the Generic look. */
export function skinFor(face: Pick<Face, "skins">, look: Look, ref: string): Skin | null {
  const kind = kindOf(look);
  const mine = face.skins.filter((s) => s.kind === kind);
  return mine.find((s) => namesSkin(s, ref)) ?? mine[0] ?? null;
}

/** The poses a manifest's view names: none on a phone of one pose. */
export function posesOf(v: Pick<Skin5View, "pose">): readonly string[] {
  return typeof v.pose === "string" ? [v.pose] : (v.pose ?? []);
}

/** A manifest's view by its key, as the format's lists name it (`ngfxe_skin::v5`'s `View::name`): its side, with `@`
 *  and its poses joined by `+` on a phone of several (`front@open`, `back@closed+open`). A look holds at most one view
 *  per side and pose, so the key is the view's own in its look. */
export function viewKey(v: Pick<Skin5View, "side" | "pose">): string {
  const poses = posesOf(v);
  return poses.length === 0 ? v.side : `${v.side}@${poses.join("+")}`;
}

/** The URL of `view`'s picture of a built-in `skin`, the file as is (a raster picture is a lossless WebP with an alpha
 *  channel, as `cargo xtask skins check` requires; a drawing is an SVG file), under `base`, the packages' folder as the
 *  page reaches it (default `skins/`, beside the app's page). */
export function skinImageUrl(skin: Pick<Skin, "package">, view: Pick<SkinView, "file">, base = "skins/"): string {
  return `${base}${base.endsWith("/") || base === "" ? "" : "/"}${skin.package}/${view.file}`;
}

/** The folder of a built-in package's small copies, beside its pictures (`ngfxe_skin::v5::CARDS`). */
export const CARDS = "card";

/** How tall the phone stands in a small copy, pixels: a card's 148 CSS pixels on a screen of three pixels to one
 *  (`ngfxe_skin::v5::CARD_HEIGHT`). */
export const CARD_HEIGHT = 444;

/** The small copy a card shows of a built-in look's front picture `file`, whose phone stands in `frame`: its file for
 *  `skinImageUrl`, and its size as a part of the picture's. Null where there is none and a card shows the picture
 *  itself: a drawing, or a phone no taller than that in it. */
export function skinCard(file: string, frame: SkinRect): { file: string; scale: number } | null {
  if (frame[3] <= CARD_HEIGHT || file.toLowerCase().endsWith(".svg")) return null;
  return { file: `${CARDS}/${file}`, scale: CARD_HEIGHT / frame[3] };
}

/** Bytes in base64 (RFC 4648, padded). */
export function base64OfBytes(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(text);
}

/** A blob's bytes in base64: how a file a save or draft brings travels in the message itself on every host (the
 *  desktop's wire carries no file alongside a command). */
export async function base64Of(blob: Blob): Promise<string> {
  return base64OfBytes(new Uint8Array(await blob.arrayBuffer()));
}

/** What a save or draft brings, as its message carries it: each new picture by name with its bytes in base64
 *  (`files`), and the copies (`copies`); each list only when not empty. */
export async function broughtOf(more: SkinSaveFiles): Promise<{ files?: SkinFileBytes[]; copies?: SkinFileCopy[] }> {
  const files = await Promise.all(
    (more.files ?? []).map(async (f) => ({ name: f.name, bytes: await base64Of(f.file) })),
  );
  const copies = more.copies ?? [];
  return { ...(files.length > 0 ? { files } : {}), ...(copies.length > 0 ? { copies } : {}) };
}
