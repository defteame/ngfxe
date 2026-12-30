// SPDX-License-Identifier: MPL-2.0
// A running build on its card (`../../features/new-phone/Build.tsx`): the stage the factory names, how far the build
// is, and how long it has run. A long build (one made by the phone's own first boot: minutes in the browser) is told
// by the phone's own steps, in thousandths of its time, so its bar moves all the way; another by its stages, a few of
// very unlike lengths. Of the first kind what is left is said too, from how fast it has gone here so far, once enough
// has run to know that: rather a little too much than too little, and never back to more but where the build has become
// much slower, a minute at a time.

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
  /** How long the build had run as it was first said, ms. */
  at: number;
}

/** The parts a build told by its phone's steps is told in (the factory's `watch::MILLE`). */
const BY_STEPS = 1000;
/** The least of the build done, in those, and the least time run, before what is left is said: the first parts go
 *  slower than the rest, and told from them alone it would be far too much. */
const LEFT_FROM = 300;
const LEFT_FROM_MS = 20_000;
/** What is said over what is reckoned: a tenth more. */
const OVER = 1.1;
/** How long a word stands before a minute more is said, ms. */
const MORE_AFTER_MS = 30_000;

/** `ms` as `m:ss`. */
function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** What is left after `ms` for `done` thousandths, `said` the last time: that itself while it is no less now, nor more
 *  than a minute more; from there on a minute more, each time it has stood for a while. */
function left(ms: number, done: number, said: Left | null): Left {
  const reckoned = (OVER * ms * (BY_STEPS - done)) / done;
  const minutes = reckoned < 60_000 ? 0 : Math.ceil(reckoned / 60_000);
  if (said === null || minutes < said.minutes) return { minutes, at: ms };
  const more = minutes > said.minutes + 1 && ms - said.at >= MORE_AFTER_MS;
  return more ? { minutes: said.minutes + 1, at: ms } : said;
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
  const says = ms !== null && ms >= LEFT_FROM_MS && of === BY_STEPS && done >= LEFT_FROM && done < of;
  const rest = says ? left(ms, done, said) : null;
  const time = ms === null ? "" : rest === null ? clock(ms) : `${clock(ms)} · ${leftWords(rest)}`;
  return { stage: words, percent, time, left: rest };
}
