// SPDX-License-Identifier: MPL-2.0
// *Try it*'s slice of the app's state (`../model/library/tryIt.ts` holds the rule): a page opened with `?try=<id>`
// walks to its phone through the app's own steps (the library listed, the module of a family offered apart loaded, the
// registry asked, the image downloaded with its row's progress, the phone made as a pre-built row's *Start* makes one,
// with a new phone's defaults and name, then started as a card's Start starts it). Its view says where it is or, when it cannot get there, why, with the way to
// Home. Every wait is bounded.

import { familyOfBuild } from "@ngfxe/core";
import type { StoreApi } from "zustand/vanilla";

import type { Core } from "../core/types";
import { decideTry, type TryFailure, type TryService } from "../model/library/tryIt";
import { rememberedKey, TRY_PHONES, tryPhoneOf } from "../model/library/tryPhones";
import { errorText } from "../shared/lib/text";
import { within } from "../shared/lib/deadline";
import { imageOf } from "./phones";
import { catalogRows } from "./premade";
import type { AppState, Deps, TrySlice, TryStage } from "./state";

/** How long each wait lasts at most, milliseconds: the library's first listing, the registry's answer, a download that
 *  moves no byte, the phone made, the phone started; a family's module loaded. */
const TRY_WAITS = {
  library: 60_000,
  family: 60_000,
  service: 30_000,
  stall: 60_000,
  make: 60_000,
  start: 60_000,
};

/** What the registry said, from the pre-built images' slice after a listing (`premade.ts`). A manifest the site does
 *  not have (`404`) is a registry with no image yet, not one that failed to answer. */
export function serviceOf(s: Pick<AppState, "images">): TryService {
  const { catalog, error, status } = s.images;
  const why = error ?? catalog?.error ?? null;
  if (why !== null) return status === 404 ? { kind: "listed", rows: [] } : { kind: "failed", why };
  if (catalog === null) return { kind: "none" };
  return { kind: "listed", rows: catalogRows(catalog) };
}

export function tryItSlice(
  core: Core,
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
  prefs: Deps["prefs"],
): TrySlice {
  /** Counts the *Try it*s begun: one given up or begun again is known by its number when its wait ends. */
  let turns = 0;

  /** Waits until `ok()` holds (the store's changes watched), `ms` at most: whether it held. */
  const settled = (ok: () => boolean, ms: number): Promise<boolean> =>
    new Promise((done) => {
      if (ok()) {
        done(true);
        return;
      }
      const finish = (v: boolean) => {
        clearTimeout(t);
        stop();
        done(v);
      };
      const t = setTimeout(() => {
        finish(ok());
      }, ms);
      const stop = core.on("library", () => {
        // the store takes the library first (its own listener came before this one)
        queueMicrotask(() => {
          if (ok()) finish(true);
        });
      });
    });

  return {
    tryIt: null,

    async startTry(id, table = TRY_PHONES) {
      const turn = ++turns;
      const row = tryPhoneOf(table, id);
      // a model still being brought up: its family, whose phones only a page that offers it runs
      const family = row === null ? null : familyOfBuild(row.build);
      const phone = family === null || (core.families?.() ?? []).includes(family) ? row : null;
      const of = { id, model: phone?.model ?? null, early: phone !== null && family !== null };
      set({ tryIt: { ...of, stage: { kind: "looking" } } });
      const alive = () => turn === turns && get().tryIt?.id === id;
      const stage = (s: TryStage) => {
        if (alive()) set({ tryIt: { ...of, stage: s } });
      };
      const fail = (failure: TryFailure) => {
        stage({ kind: "failed", failure });
      };
      if (phone === null) {
        fail({ kind: "unknown" });
        return;
      }

      /** The phone `key` started (its card's Start): its page once it opens. */
      const open = async (key: string) => {
        stage({ kind: "starting" });
        prefs.set(rememberedKey(id), key);
        await within(get().startPhone(key), TRY_WAITS.start, undefined);
        if (!alive()) return;
        if (await settled(() => get().phone !== null || get().keptAsk !== null, 1_000)) {
          // its page, or for a phone an older ngfxe kept, the question Start asks, on Home
          if (get().phone === null) get().goHome();
          set({ tryIt: null });
          return;
        }
        fail({ kind: "start", why: get().message?.text ?? "the phone did not open in time" });
      };

      /** The phone made of the firmware image `image` with a new phone's defaults (as a pre-built row's *Start* makes
       *  one), then started. */
      const make = async (image: string) => {
        stage({ kind: "making" });
        const key = await within(get().makeNew(image, false), TRY_WAITS.make, null);
        if (!alive()) return;
        if (key === null) {
          fail({ kind: "make", why: get().flow.error ?? "it was not made in time" });
          return;
        }
        await open(key);
      };

      /** The offer's row `row` downloaded (the model page's *Download*), then its phone made. */
      const fetch = async (row: string) => {
        stage({ kind: "downloading", row });
        // the watch's word that the download stopped moving (set in its timer)
        const watched = { stalled: false };
        let seen = -1;
        let since = Date.now();
        const watch = setInterval(() => {
          const t = get().images.transfers[row];
          const done = t?.kind === "running" ? t.done : -1;
          if (done !== seen) {
            seen = done;
            since = Date.now();
          } else if (Date.now() - since >= TRY_WAITS.stall) {
            watched.stalled = true;
            get().cancelImage(row);
          }
        }, 1_000);
        try {
          await get().fetchImage(row, false);
        } finally {
          clearInterval(watch);
        }
        if (!alive()) return;
        const t = get().images.transfers[row];
        if (watched.stalled) {
          fail({ kind: "stalled" });
          return;
        }
        if (t?.kind !== "done") {
          fail({ kind: "download", why: t?.kind === "failed" ? t.why : "the download was cancelled" });
          return;
        }
        // the library lists the image a moment after the download ends: *Start* takes it from there
        await settled(() => imageOf(get(), t.key) !== undefined, TRY_WAITS.library);
        if (!alive()) return;
        await make(t.key);
      };

      // the library as this browser holds it, first listed
      const listed = () => get().library !== null && !get().scanning && !get().dspBusy;
      await settled(listed, TRY_WAITS.library);
      if (!alive()) return;
      // a family's phones are listed, and their images kept, by its own module alone: that one first (its model's page
      // does the same), and the library as it lists it
      if (family !== null && family !== get().family) {
        await within(get().setFamily(family), TRY_WAITS.family, undefined);
        if (!alive()) return;
        if (get().family !== family) {
          fail({ kind: "make", why: get().message?.text ?? "its part of ngfxe did not load in time" });
          return;
        }
        await settled(listed, TRY_WAITS.library);
        if (!alive()) return;
      }
      const decide = (service: TryService) =>
        decideTry({
          phone,
          phones: get().library?.phones ?? [],
          images: get().library?.images ?? [],
          remembered: prefs.get(rememberedKey(id)),
          service,
        });
      let next = decide({ kind: "unasked" });
      if (next.kind === "ask") {
        stage({ kind: "asking" });
        const answered = await within(
          get()
            .listImages()
            .then(() => true),
          TRY_WAITS.service,
          false,
        );
        if (!alive()) return;
        next = decide(answered ? serviceOf(get()) : { kind: "failed", why: "it did not answer in time" });
      }
      try {
        switch (next.kind) {
          case "open":
            await open(next.phone);
            return;
          case "make":
            await make(next.image);
            return;
          case "fetch":
            await fetch(next.row);
            return;
          case "fail":
            fail(next.failure);
            return;
          case "ask":
            fail({ kind: "unavailable", why: "it was not asked" });
            return;
        }
      } catch (e) {
        fail({ kind: "make", why: errorText(e) });
      }
    },

    endTry() {
      const t = get().tryIt;
      turns++;
      if (t?.stage.kind === "downloading") get().cancelImage(t.stage.row);
      set({ tryIt: null });
      get().goHome();
    },
  };
}
