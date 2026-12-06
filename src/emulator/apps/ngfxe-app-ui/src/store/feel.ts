// SPDX-License-Identifier: MPL-2.0
// What the person feels of the phone (`../core/haptics.ts`: what this device can do): a finger's key press felt as a
// tick, and the running phone's vibra followed while its motor runs, by the device's vibration (Android's), the phone's
// edges buzzing on the stage (`../features/phone/face/useVibraLook.ts`) and a soft buzz with the phone's sound. Each is
// the person's choice, kept per browser for every phone: the tick, the vibration and the buzz on unless switched off;
// the look on where the device cannot vibrate, else off unless switched on; the buzz's level its fallback
// (`../core/buzz.ts`'s `LEVEL`) unless set.
//
// The vibra runs while the phone is on, its motor runs and its machine is not paused (a paused machine's motor is
// frozen); the buzz only while the phone's sound is on, as part of it.

import type { StoreApi } from "zustand/vanilla";

import { LEVEL } from "../core/buzz";
import { NO_FEEL, type Haptics } from "../core/haptics";
import type { VibraAhead, VibraHeard } from "../core/types";
import type { AppState, Deps, FeelSlice } from "./state";

/** The key presses' tick, kept per browser: `off`, else on. */
export const HAPTICS_KEY = "ngfxe.haptics";
/** The device's vibration with the phone's vibra: `off`, else on. */
export const VIBRATE_KEY = "ngfxe.vibra.vibrate";
/** The phone's look while its vibra runs (its edges buzzing): `on` or `off`, else on where the device cannot vibrate.
 *  Kept under the name it had when the phone shook instead, so a choice made then carries over. */
export const VIBRA_LOOK_KEY = "ngfxe.vibra.shake";
/** The buzz while the phone's vibra runs: `off`, else on. */
export const BUZZ_KEY = "ngfxe.vibra.buzz";
/** The buzz's level: whole decibels in `LEVEL`'s range (`../core/buzz.ts`), else its fallback (a browser that kept only
 *  the buzz's on or off hears the fallback, quieter than before). */
export const BUZZ_LEVEL_KEY = "ngfxe.vibra.buzz.level";

/** A kept choice: `on` or `off`, else `dflt`. */
function keptOf(v: string | null, dflt: boolean): boolean {
  return v === "on" ? true : v === "off" ? false : dflt;
}

/** A kept buzz level: whole decibels within `LEVEL`'s range, else its fallback. */
export function buzzLevelOf(v: string | null): number {
  const db = v === null || v.trim() === "" ? Number.NaN : Number(v);
  return Number.isInteger(db) && db >= LEVEL.min && db <= LEVEL.max ? db : LEVEL.fallback;
}

/** The slice over the store's `set` and `get`. */
export function feelSlice(set: (partial: Partial<AppState>) => void, get: () => AppState, deps: Deps): FeelSlice {
  const feel = deps.haptics?.feel ?? NO_FEEL;
  const keep = (key: string, field: "haptics" | "vibraVibrate" | "vibraLook" | "vibraBuzz", on: boolean) => {
    deps.prefs.set(key, on ? "on" : "off");
    set({ [field]: on });
  };
  return {
    feel,
    haptics: keptOf(deps.prefs.get(HAPTICS_KEY), true),
    vibraVibrate: keptOf(deps.prefs.get(VIBRATE_KEY), true),
    vibraLook: keptOf(deps.prefs.get(VIBRA_LOOK_KEY), !feel.vibra),
    vibraBuzz: keptOf(deps.prefs.get(BUZZ_KEY), true),
    vibraBuzzLevel: buzzLevelOf(deps.prefs.get(BUZZ_LEVEL_KEY)),
    setHaptics(on) {
      keep(HAPTICS_KEY, "haptics", on);
    },
    setVibraVibrate(on) {
      keep(VIBRATE_KEY, "vibraVibrate", on);
    },
    setVibraLook(on) {
      keep(VIBRA_LOOK_KEY, "vibraLook", on);
    },
    setVibraBuzz(on) {
      keep(BUZZ_KEY, "vibraBuzz", on);
    },
    setVibraBuzzLevel(db) {
      const level = buzzLevelOf(String(db));
      deps.prefs.set(BUZZ_LEVEL_KEY, String(level));
      set({ vibraBuzzLevel: level });
    },
    previewBuzzLevel(db) {
      // as the slider moves: heard at once, kept only once it settles (`setVibraBuzzLevel`)
      deps.haptics?.buzzLevel(buzzLevelOf(String(db)));
    },
    tick() {
      if (get().haptics) deps.haptics?.tick();
    },
    takeTap() {
      return deps.haptics?.takeTap() ?? false;
    },
  };
}

/** The running phone is on and its machine not paused: its motor can run. */
function phoneRuns(s: AppState): boolean {
  const p = s.phone;
  return p !== null && p.state === "running" && p.status.powered && !p.status.paused;
}

/** The running phone's vibra runs: the phone on, its motor running, its machine not paused. */
export function vibraRuns(s: AppState): boolean {
  return phoneRuns(s) && s.phone?.status.vibra === true;
}

/** The phone's look of its vibra shows now: the vibra runs and the person wants it. */
export function vibraShows(s: AppState): boolean {
  return s.vibraLook && vibraRuns(s);
}

/** The store's vibra motor (`../model/feel/motor.ts`) following the status's report of it as the store changes: running
 *  while `vibraRuns`. Returns its end. */
export function followMotor(store: StoreApi<AppState>): () => void {
  const follow = (s: AppState) => {
    s.vibra.set(vibraRuns(s));
  };
  follow(store.getState());
  return store.subscribe(follow);
}

/** The device's vibration and the buzz following the phone's vibra as the store changes (the status's report of the
 *  motor, the person's choices, the phone's sound). Where the page's sound carries the motor (`heard`: the core's
 *  `onVibraHeard`), they follow it as heard: the device's vibration from each state's moment at the output, the buzz
 *  from the sound's sink itself, its set woken ahead of its sound and kept while an on is on the way (`ahead`: the
 *  core's `onVibraAhead`; one more at once, one fewer from its moment at the output, with the state it brings), so the
 *  sink's motor never starts with no set to drive. Returns its end. */
export function followVibra(
  store: StoreApi<AppState>,
  haptics: Haptics,
  heard?: (f: (e: VibraHeard | null) => void) => () => void,
  ahead?: (f: (e: VibraAhead | null) => void) => () => void,
): () => void {
  let vibrating = false;
  let buzzing = false;
  let buzzHeard: boolean | null = null;
  let buzzAhead = false;
  /** The buzz's level as last given (none yet: given at the start). */
  let buzzLevel: number | null = null;
  /** The motor as the sound is heard, from each state's moment; null where the sound does not carry it. */
  let motor: boolean | null = null;
  /** The ons on the sound's way: as the core last said them, and as followed (one more at once, one fewer from its
   *  moment, never fewer than are on the way). */
  let saidOns = 0;
  let ons = 0;
  /** The states heard, and the ons let go of, each waiting for its moment, in order. */
  const due = new Set<number>();
  const dueOns = new Set<number>();
  const drop = (set: Set<number>) => {
    for (const id of set) window.clearTimeout(id);
    set.clear();
  };
  const follow = (s: AppState) => {
    const runs = vibraRuns(s);
    const felt = motor === null ? runs : motor && phoneRuns(s);
    const wanted = s.vibraBuzz && s.phone?.options.sound === true;
    const v = felt && s.vibraVibrate && s.feel.vibra;
    const b = runs && wanted;
    const bh = wanted && phoneRuns(s) ? motor : null;
    const ba = wanted && phoneRuns(s) && ons > 0;
    if (v !== vibrating) {
      vibrating = v;
      haptics.vibrate(v);
    }
    if (b !== buzzing) {
      buzzing = b;
      haptics.buzz(b);
    }
    if (bh !== buzzHeard) {
      buzzHeard = bh;
      haptics.buzzHeard(bh);
    }
    if (ba !== buzzAhead) {
      buzzAhead = ba;
      haptics.buzzAhead(ba);
    }
    if (s.vibraBuzzLevel !== buzzLevel) {
      buzzLevel = s.vibraBuzzLevel;
      haptics.buzzLevel(buzzLevel);
    }
  };
  /** `f` at `when` (the page's clock; at once where that has passed), kept in `set` until then. */
  const at = (set: Set<number>, when: number, f: () => void) => {
    const id = window.setTimeout(
      () => {
        set.delete(id);
        f();
        follow(store.getState());
      },
      Math.max(0, when - performance.now()),
    );
    set.add(id);
  };
  /** None on the way any more (the sound no longer carries the vibra), and nothing let go of later either. */
  const noneAhead = () => {
    drop(dueOns);
    saidOns = 0;
    ons = 0;
  };
  follow(store.getState());
  const off = store.subscribe(follow);
  const unheard = heard?.((e) => {
    if (e === null) {
      // the sound no longer carries the motor: the status's from now
      drop(due);
      motor = null;
      noneAhead();
      follow(store.getState());
      return;
    }
    at(due, e.at, () => {
      motor = e.on;
    });
  });
  const unahead = ahead?.((e) => {
    if (e === null) {
      noneAhead();
      follow(store.getState());
      return;
    }
    const d = e.ons - saidOns;
    saidOns = e.ons;
    if (d > 0) {
      // one more on the way: ready now, ahead of its sound
      ons += d;
      follow(store.getState());
    } else if (d < 0) {
      // one fewer: from its moment at the output, with the state its sample brings (said just before it)
      at(dueOns, e.at, () => {
        ons = Math.max(0, ons + d);
      });
    }
  });
  return () => {
    off();
    unheard?.();
    unahead?.();
    drop(due);
    drop(dueOns);
    if (vibrating) haptics.vibrate(false);
    if (buzzing) haptics.buzz(false);
    if (buzzHeard !== null) haptics.buzzHeard(null);
    if (buzzAhead) haptics.buzzAhead(false);
  };
}
