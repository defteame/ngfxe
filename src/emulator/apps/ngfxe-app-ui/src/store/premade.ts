// SPDX-License-Identifier: MPL-2.0
// The pre-built flash images' slice of the app's state, spread into `store.ts`: the registry's offer as the core
// answers it, grouped by model and hardware revision, and each download's progress, with Cancel. In a browser the
// registry is the one the page's environment names (`env.json`'s `images`, asked with the site's cookies), else the
// page's own (`/images/`), or `?images=`'s. On the desktop it is the host's (`image_server`: `NGFXE_IMAGE_SERVER`, else
// the local images folder and the registries `registries.toml` keeps, ngfxe's own off until switched on, their lists
// merged), which *Settings › Registries…* and the list's banner change (`setImageSource`). The core checks every byte
// and installs the die where a dropped die cache goes (with its `origin`: a pre-built image); the slice only asks and
// shows.

import type { StoreApi } from "zustand/vanilla";

import type { ImageCard, ImageOffer, ImageOfferRow, Core, ImageTransfer } from "../core/types";
import { flagOn, pageFlags } from "../core/flags";
import { errorText } from "../shared/lib/text";
import { hostCan } from "./can";
import type { AppState, ImagesState, PremadeSlice } from "./state";

/** The offer's rows in their order. */
export function catalogRows(c: ImageOffer | null): ImageOfferRow[] {
  return c?.groups.flatMap((g) => g.rows) ?? [];
}

/** How large the image `i` of the library is, with every flash memory that came: its registry row's size where it came
 *  from one (their sum), else its file's and the size of the medium kept beside it. */
export function imageSize(s: Pick<AppState, "images">, i: Pick<ImageCard, "key" | "size" | "media">): number {
  return catalogRows(s.images.catalog).find((r) => r.key === i.key)?.size ?? i.size + (i.media ?? 0);
}

const isAbort = (e: unknown): boolean => e instanceof Error && e.name === "AbortError";

/** The most a new image waits to be listed by the library after its download ends, ms (it is, a moment after). */
const LISTED_MS = 60_000;

/** The most a download waits for the registry's list that is being read, ms. */
const LISTING_MS = 30_000;

export function premadeSlice(core: Core, set: StoreApi<AppState>["setState"], get: () => AppState): PremadeSlice {
  const patch = (p: Partial<ImagesState>) => {
    set({ images: { ...get().images, ...p } });
  };
  /** An offer asked for (the host's own server, or `server`): the section's state from its answer. */
  const list = async (server?: string) => {
    if (!core.catalog || get().info?.capabilities.includes("premade") === false) return;
    // the pre-built images' kill switch (the flag `images.premade`): off, never asked or shown
    if (!flagOn(pageFlags(), "images.premade")) return;
    // a host that keeps its registry shows the section with or without one (the person names one there)
    const own = hostCan(get(), "image_server");
    patch({ loading: true });
    try {
      const offer = await core.catalog(server).catch((e: unknown) => {
        // the core was changed for its other module meanwhile (a family's model page opened): that one is asked
        if (!get().dspBusy || !core.catalog) throw e;
        return core.catalog(server);
      });
      took(offer, own);
    } catch (e) {
      patch({ loading: false, error: errorText(e), status: null });
    }
  };
  /** An offer taken where the host keeps the registry (`own`) but it is switched off there: no section. */
  const took = (c: ImageOffer, own: boolean) => {
    if (c.off === true) {
      patch({ loading: false, catalog: c, error: null, status: null, shown: false });
      return;
    }
    const ok = c.error === null;
    patch({
      loading: false,
      catalog: ok || own ? c : get().images.catalog,
      error: c.error,
      status: c.status ?? null,
      shown: get().images.shown || ok || own,
    });
  };
  const note = (id: string, t: ImageTransfer) => {
    patch({ transfers: { ...get().images.transfers, [id]: t } });
  };
  return {
    images: { shown: false, loading: false, catalog: null, error: null, status: null, transfers: {}, then: {} },

    // a host that serves no pre-built images (its `ready` says so) is not asked
    listImages: () => list(),

    async fetchImage(id, replace) {
      if (!core.fetchImage || get().images.transfers[id]?.kind === "running") return;
      const row = catalogRows(get().images.catalog).find((r) => r.id === id);
      const off = core.on("image", (e) => {
        if (e.id === id) note(id, e.transfer);
      });
      note(id, { kind: "running", done: 0, total: row?.download ?? 0, resumed: 0 });
      // the core just changed for its other module (a family's model page opened) knows no image before it has read the
      // registry itself: the rows shown meanwhile are the other's
      const until = Date.now() + LISTING_MS;
      while ((get().dspBusy || get().images.loading) && Date.now() < until)
        await new Promise((ok) => setTimeout(ok, 25));
      try {
        note(id, { kind: "done", key: await core.fetchImage(id, replace) });
      } catch (e) {
        // the core's own end is noted already (its words, or the cancel); this is for a core that went away
        if (get().images.transfers[id]?.kind === "running") {
          note(id, isAbort(e) ? { kind: "cancelled" } : { kind: "failed", why: errorText(e) });
        }
      } finally {
        off();
      }
      await get().listImages();
    },

    cancelImage(id) {
      core.cancelImage?.(id);
    },

    async fetchThen(id, replace, then) {
      if (get().images.transfers[id]?.kind === "running") return;
      patch({ then: { ...get().images.then, [id]: then } });
      try {
        await get().fetchImage(id, replace);
      } finally {
        patch({ then: Object.fromEntries(Object.entries(get().images.then).filter(([k]) => k !== id)) });
      }
      const t = get().images.transfers[id];
      if (t?.kind !== "done") return;
      // the library lists the image a moment after the download ends, as it was read once the look at them all is over
      // (one that took another's place has that one's key)
      const listed = () => {
        const lib = get().library;
        return lib !== null && !lib.busy && lib.images.some((i) => i.key === t.key);
      };
      const t0 = Date.now();
      while (!listed() && Date.now() - t0 < LISTED_MS) await new Promise((ok) => setTimeout(ok, 50));
      if (!listed()) {
        get().say("The flash image is downloaded but not listed yet. Wait a moment, then press its Start.", true);
        return;
      }
      if (then === "start") await get().startNewFrom(t.key);
      else get().configureNew(t.key);
    },

    async setImageSource(settings) {
      if (!core.imageSource || !hostCan(get(), "image_server")) return null;
      patch({ loading: true });
      try {
        const c = await core.imageSource(settings);
        // on again: the section comes back with the offer
        if (c.off !== true) patch({ shown: true });
        took(c, true);
        return c;
      } catch (e) {
        patch({ loading: false, error: errorText(e), status: null });
        return null;
      }
    },
  };
}
