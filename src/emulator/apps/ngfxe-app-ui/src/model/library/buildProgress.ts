// SPDX-License-Identifier: MPL-2.0
// A running build on its card (`../../features/new-phone/Build.tsx`): the stage the factory names, how far the build
// is, and how long it has run. A long build (one made by the phone's own first boot: minutes in the browser) is told
// by the phone's own steps, in thousandths, so its bar moves all the way; another by its stages. Once enough
// has run to say, what is left too, from how fast it has gone so far: to the nearest minute, and never back to more for
// a stage that only goes a little slower.

/** A running build in words. */
export interface Running {
  /** The stage, as a sentence starts. */
  stage: string;
  /** How far the build is, whole percent. */
  percent: number;
  /** How long it has run (`m:ss`), and what is left where that can be said. */
  time: string;
  /** What `time` says is left, for the next reckoning ([`running`]); null: it says none. */
  left: Left | null;
}

/** What was said to be left. */
export interface Left {
  /** Whole minutes; 0: under one. */
  minutes: number;
  /** What was reckoned as it was first said, ms. */
  reckoned: number;
}

/** The least of the build done, and the least time run, before what is left is said. */
const LEFT_FROM_PERCENT = 5;
const LEFT_FROM_MS = 20_000;
/** How much more than when it was last said has to be left before more is said, ms. */
const MORE_FROM_MS = 30_000;

/** `ms` as `m:ss`. */
function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** What is left of `ms` run for `percent` done, `said` the last time: that itself while the minutes are the same, or are
 *  more with less than half a minute grown since. */
function left(ms: number, percent: number, said: Left | null): Left {
  const reckoned = (ms * (100 - percent)) / percent;
  const minutes = reckoned < 60_000 ? 0 : Math.round(reckoned / 60_000);
  const stays =
    said !== null && (minutes === said.minutes || (minutes > said.minutes && reckoned - said.reckoned <= MORE_FROM_MS));
  return stays ? said : { minutes, reckoned };
}

/** [`Left`] in plain words. */
function leftWords(l: Left): string {
  return l.minutes === 0 ? "under a minute left" : `about ${l.minutes} min left`;
}

/** A running build's stage `stage`, `done` of `of`, `ms` after it began (none: not known), `said` what was last said to
 *  be left ([`Running.left`]). */
export function running(stage: string, done: number, of: number, ms: number | null, said: Left | null = null): Running {
  const percent = of > 0 ? Math.min(100, Math.floor((100 * Math.max(0, done)) / of)) : 0;
  const words = stage.charAt(0).toUpperCase() + stage.slice(1);
  const says = ms !== null && percent >= LEFT_FROM_PERCENT && percent < 100 && ms >= LEFT_FROM_MS;
  const rest = says ? left(ms, percent, said) : null;
  const time = ms === null ? "" : rest === null ? clock(ms) : `${clock(ms)} · ${leftWords(rest)}`;
  return { stage: words, percent, time, left: rest };
}
