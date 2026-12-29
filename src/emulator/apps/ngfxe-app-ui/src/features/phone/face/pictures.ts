// SPDX-License-Identifier: MPL-2.0
// The pictures of the phone shown, each fetched and decoded once and kept while the phone is on the page. A picture is
// painted only whole and decoded (`./PhotoPhone.tsx`), which takes some frames each time it is asked for, in the
// browser's cache or not: a phone that opens would show an empty page between its two positions. So once the picture
// shown is there, those of the phone's other positions are got ahead (`usePicturesAhead`), a picture had already is
// painted with the first frame of its position, and one still on its way is waited for with the phone as it stood
// (`useScenePictured`). How far the phone reaches in a picture is read off it as it comes (`useCases`).

import { useCallback, useEffect, useState, useSyncExternalStore } from "react";

import type { Core, Skin, SkinPicture } from "../../../core/types";
import type { Presenter } from "../../../model/skin/presenter";
import type { Scene } from "../../../model/skin/scene";
import { silhouetteOf, type Silhouette } from "../../../model/skin/silhouette";
import { shownViews } from "../../../model/skin/views";
import { useApp, useAppStore, useCore } from "../../../store/context";
import type { AppStore } from "../../../store/store";

/** The longest the phone stays as it stood for the next position's picture, ms: past it the position is shown without
 *  one. */
export const LONGEST_MS = 3000;

interface Picture {
  /** Its address, once it is whole and decoded. */
  url: string | null;
  readonly came: Promise<string>;
  /** What decoded it: kept, the browser keeps the picture with it. */
  img: HTMLImageElement | null;
  /** How far the phone reaches in it, once it is decoded; null where that cannot be read. */
  reach: Silhouette | null;
}

/** A page's pictures over its core. */
class Pictures {
  readonly #core: Pick<Core, "skinUrl">;
  readonly #had = new Map<string, Picture>();
  readonly #told = new Set<() => void>();
  #came = 0;

  constructor(core: Pick<Core, "skinUrl">) {
    this.#core = core;
  }

  /** Tells `f` of each picture that comes, until what it gives back is called. */
  readonly onCame = (f: () => void): (() => void) => {
    this.#told.add(f);
    return () => {
      this.#told.delete(f);
    };
  };

  /** How many have come. */
  readonly came = (): number => this.#came;

  /** How far the phone reaches in the picture; null until it is there. */
  reach(skin: Skin, file: SkinPicture): Silhouette | null {
    return this.#had.get(keyOf(skin, file))?.reach ?? null;
  }

  /** The picture's address where it is whole and decoded already, else null. */
  had(skin: Skin, file: SkinPicture): string | null {
    return this.#had.get(keyOf(skin, file))?.url ?? null;
  }

  /** The picture's address once it is whole and decoded, or known not to decode (the `<img>` that shows it then reports
   *  the error); rejects where it cannot be had, and is asked for anew the next time. */
  get(skin: Skin, file: SkinPicture): Promise<string> {
    const key = keyOf(skin, file);
    const was = this.#had.get(key);
    if (was !== undefined) return was.came;
    const load = async (): Promise<string> => {
      const url = await this.#core.skinUrl(skin, file);
      if (url === null) throw new Error("no picture");
      const img = new Image();
      img.src = url;
      await img.decode().catch(() => undefined);
      own.url = url;
      own.img = img;
      own.reach = silhouetteOf(img);
      this.#came++;
      for (const f of [...this.#told]) f();
      return url;
    };
    const own: Picture = { url: null, img: null, reach: null, came: Promise.resolve().then(load) };
    this.#had.set(key, own);
    own.came.catch(() => {
      if (this.#had.get(key) === own) this.#had.delete(key);
    });
    return own.came;
  }

  /** Lets go of every picture but those of `skin`'s views (null: of all). */
  keep(skin: Skin | null): void {
    const own = new Set(skin?.views.map((v) => keyOf(skin, v)));
    for (const key of [...this.#had.keys()]) if (!own.has(key)) this.#had.delete(key);
  }
}

const keyOf = (skin: Skin, file: SkinPicture): string => `${skin.package}/${file.file}/${file.sha256}`;

const all = new WeakMap<AppStore, Pictures>();

/** The page's pictures, let go of as its phone goes. */
function usePictures(): Pictures {
  const core = useCore();
  const store = useAppStore();
  const had = all.get(store);
  if (had !== undefined) return had;
  const made = new Pictures(core);
  all.set(store, made);
  store.subscribe((s, was) => {
    if (s.phone === null && was.phone !== null) made.keep(null);
  });
  return made;
}

/** The address of `file` of `skin`, whole and decoded: with the first render where it is had already, else the one shown
 *  before (none: null) until it is; `failed` is told of one that cannot be had. */
export function usePicture(
  skin: Skin | null,
  file: SkinPicture | undefined,
  failed: { readonly current: () => void },
): string | null {
  const pictures = usePictures();
  const [came, setCame] = useState<string | null>(null);
  useEffect(() => {
    if (skin === null || file === undefined) return;
    let live = true;
    pictures.get(skin, file).then(
      (url) => {
        if (live) setCame(url);
      },
      () => {
        if (live) failed.current();
      },
    );
    return () => {
      live = false;
    };
  }, [pictures, skin, file, failed]);
  return skin === null || file === undefined ? null : (pictures.had(skin, file) ?? came);
}

/** The pictures of a presenter's views in a pose (none of a drawn phone). */
function filesOf(presenter: Presenter, views: readonly string[]): SkinPicture[] {
  if (presenter.kind !== "picture") return [];
  return presenter.skin?.views.filter((v) => views.includes(v.id)) ?? [];
}

/** How far the phone reaches in the picture of one of the presenter's views; null until it is there, and of a drawn
 *  phone. Another function each time a picture came. */
export function useCases(presenter: Presenter): (view: string) => Silhouette | null {
  const pictures = usePictures();
  const came = useSyncExternalStore(pictures.onCame, pictures.came);
  const { skin } = presenter;
  return useCallback(
    (id) => {
      const view = came === 0 ? undefined : skin?.views.find((v) => v.id === id);
      return skin === null || view === undefined ? null : pictures.reach(skin, view);
    },
    [pictures, skin, came],
  );
}

/** Gets the pictures of the phone's other positions once those of `scene` are there, and lets go of another skin's. */
export function usePicturesAhead(presenter: Presenter, scene: Scene): void {
  const pictures = usePictures();
  const saved = useApp((s) => s.phone?.options.views);
  const lost = useApp((s) => s.phone?.lostViews);
  const { pose } = scene;
  useEffect(() => {
    const { skin, face } = presenter;
    if (skin === null || face.poses.length < 2) return;
    let live = true;
    const get = (p: number) =>
      Promise.allSettled(
        filesOf(presenter, shownViews(presenter, p, saved ?? [], lost)).map((f) => pictures.get(skin, f)),
      );
    void get(pose).then(() => {
      if (live) for (const p of face.poses.keys()) if (p !== pose) void get(p);
    });
    return () => {
      live = false;
    };
  }, [pictures, presenter, pose, saved, lost]);
  useEffect(() => {
    pictures.keep(presenter.skin);
  }, [pictures, presenter]);
}

/** The scene to draw: `next`, but as the phone takes another position the one it stood in until the pictures of the next
 *  are there, or cannot be had, or have been waited for long enough. */
export function useScenePictured(presenter: Presenter, next: Scene): Scene {
  const pictures = usePictures();
  const [last, setLast] = useState({ presenter, scene: next });
  // the position whose pictures were waited for
  const [waited, setWaited] = useState<number | null>(null);
  const { skin } = presenter;
  const views = next.items.map((i) => i.view).join("\n");
  const { pose } = next;
  const waits =
    last.presenter === presenter &&
    last.scene.pose !== pose &&
    waited !== pose &&
    skin !== null &&
    filesOf(presenter, views.split("\n")).some((f) => pictures.had(skin, f) === null);
  // a phone of one position never waits: nothing of it is kept
  const moves = presenter.face.poses.length > 1;
  if (moves && !waits && (last.scene !== next || last.presenter !== presenter)) setLast({ presenter, scene: next });
  useEffect(() => {
    if (!waits) return;
    const done = () => {
      setWaited(pose);
    };
    const longest = setTimeout(done, LONGEST_MS);
    let live = true;
    void Promise.allSettled(filesOf(presenter, views.split("\n")).map((f) => pictures.get(skin, f))).then(() => {
      if (live) done();
    });
    return () => {
      live = false;
      clearTimeout(longest);
    };
  }, [waits, pictures, presenter, skin, pose, views]);
  return waits ? last.scene : next;
}
