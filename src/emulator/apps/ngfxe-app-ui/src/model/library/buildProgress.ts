// SPDX-License-Identifier: MPL-2.0
// A running build on its card (`../../features/new-phone/Build.tsx`): the stage the factory names, how far the build
// is, and how long it has run. A long build (the 6230's, made by its package's own first boot: minutes in the browser)
// is told by the phone's own steps, in thousandths, so its bar moves all the way; another by its stages. Once enough
// has run to say, what is left too, from how fast it has gone so far.

/** A running build in words. */
export interface Running {
  /** The stage, as a sentence starts. */
  stage: string;
  /** How far the build is, whole percent. */
  percent: number;
  /** How long it has run (`m:ss`), and what is left where that can be said. */
  time: string;
}

/** The least of the build done, and the least time run, before what is left is said. */
const LEFT_FROM_PERCENT = 5;
const LEFT_FROM_MS = 20_000;

/** `ms` as `m:ss`. */
function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** What is left of `ms` run for `percent` done, in plain words. */
function left(ms: number, percent: number): string {
  const rest = (ms * (100 - percent)) / percent;
  return rest < 60_000 ? "under a minute left" : `about ${Math.ceil(rest / 60_000)} min left`;
}

/** A running build's stage `stage`, `done` of `of`, `ms` after it began (none: not known). */
export function running(stage: string, done: number, of: number, ms: number | null): Running {
  const percent = of > 0 ? Math.min(100, Math.floor((100 * Math.max(0, done)) / of)) : 0;
  const words = stage.charAt(0).toUpperCase() + stage.slice(1);
  const time =
    ms === null
      ? ""
      : percent >= LEFT_FROM_PERCENT && percent < 100 && ms >= LEFT_FROM_MS
        ? `${clock(ms)} · ${left(ms, percent)}`
        : clock(ms);
  return { stage: words, percent, time };
}
