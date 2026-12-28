// SPDX-License-Identifier: MPL-2.0
// Where the landing page's links go, for the environment it is built for (`local`, `dev` or `prod`: Vite's `--mode`,
// else `NGFXE_ENV`, else `local`). The environment's file (`deploy/env/<env>.json`, which the app's environment also
// comes from) names the app's origin as `app`: *Web app* opens it, *Try it now* its `try/6220`. The local file names
// none; its app is `npm run preview`'s. The downloads, the source, the licence, the vote, the roadmap and the DCT-3
// emulator are the same everywhere (`release.ts`). The file also says where the site itself is (`site`, for the page's
// address in search results and shared links; the local one names none) and, by its flags, which phones the app offers.

import { offeredModels } from "@ngfxe/core/offered";

import {
  AUTHOR_PAGE,
  DCT3,
  DCT3_AUTHOR_SOURCE,
  DESKTOP_DOWNLOAD,
  LICENCE,
  OTHER_DOWNLOADS,
  REPOSITORY,
  ROADMAP,
  VOTE,
} from "./release.ts";

/** The environments a site is built for. */
export const ENVS = ["local", "dev", "prod"] as const;
export type Env = (typeof ENVS)[number];

/** The local environment's app: `npm run preview`'s (the web build on 127.0.0.1:8431, the app at `/app/`). */
export const LOCAL_APP = "http://127.0.0.1:8431/app/";

/** *Try it*'s phone under the app's root: the Nokia 6220, opened at once (the app's `try/<id>/` page). */
const TRY_PATH = "try/6220"; // not-a-model-name: the phone the site opens first

/** Where each of the page's links goes. */
export interface Targets {
  env: Env;
  /** The site's own address, null for a page that has none (`local`). */
  site: string | null;
  /** The phones the web app offers, by name, in its Home's order. */
  phones: string[];
  /** The web app (its Home). */
  app: string;
  /** *Try it*: the 6220 straight to its phone page. */
  tryIt: string;
  /** The desktop app's portable zip, then the release's other files. */
  desktop: string;
  otherDownloads: string;
  /** The source, then the licence. */
  source: string;
  licence: string;
  /** The project's author's profile (the foot's credit). */
  author: string;
  /** The vote for the next phone and the roadmap (under the ways in, each in a new tab). */
  vote: string;
  roadmap: string;
  /** The DCT-3 emulator and its author's source (the DCT-3 line's, under the ways in). */
  dct3: string;
  dct3Author: string;
}

/** The environment a build is for: Vite's mode when it names one (`--mode dev`), else `given` (`NGFXE_ENV`), else
 *  `local`. Anything else is refused. */
export function envOf(mode: string, given: string | undefined): Env {
  const pick = (ENVS as readonly string[]).includes(mode) ? mode : (given ?? "").trim();
  if (pick === "") return "local";
  if (!(ENVS as readonly string[]).includes(pick)) {
    throw new Error(`the site is built for local, dev or prod: not "${pick}" (NGFXE_ENV, or --mode)`);
  }
  return pick as Env;
}

/** The app's root for `env`: the origin `file` (the environment's file, parsed) names as `app`, an http(s) origin with
 *  no path, query or fragment; `LOCAL_APP` where the local file names none. A hosted environment's file without one,
 *  or with another value, is refused. */
export function appOf(env: Env, file: unknown): string {
  const given = typeof file === "object" && file !== null ? (file as Record<string, unknown>).app : undefined;
  if (given === undefined || given === null) {
    if (env === "local") return LOCAL_APP;
    throw new Error(`deploy/env/${env}.json names no app (its origin, \`app\`): the site's buttons open it`);
  }
  return originOf(env, "app", given);
}

/** `given`, the environment file's `key`, as an address: an http(s) origin with no path, query or fragment. Anything
 *  else is refused. */
function originOf(env: Env, key: string, given: unknown): string {
  const where = `deploy/env/${env}.json`;
  if (typeof given !== "string") throw new Error(`${where}: ${key} is not an origin`);
  let at: URL;
  try {
    at = new URL(given);
  } catch {
    throw new Error(`${where}: ${key} "${given}" is not an origin`);
  }
  const origin = ["http:", "https:"].includes(at.protocol) && `${at.origin}/` === at.href;
  if (!origin) throw new Error(`${where}: ${key} "${given}" is not an http(s) origin (no path, query or fragment)`);
  return at.href;
}

/** The site's own address for `env`: the origin its file names as `site`, or null where the local file names none. */
export function siteOf(env: Env, file: unknown): string | null {
  const given = typeof file === "object" && file !== null ? (file as Record<string, unknown>).site : undefined;
  if (given === undefined || given === null) {
    if (env === "local") return null;
    throw new Error(`deploy/env/${env}.json names no site (its origin, \`site\`): the page's own address`);
  }
  return originOf(env, "site", given);
}

/** The flags `file` sets (the environment's `flags`), none where it names none. */
function flagsOf(file: unknown): Record<string, unknown> {
  const given = typeof file === "object" && file !== null ? (file as Record<string, unknown>).flags : undefined;
  return typeof given === "object" && given !== null ? (given as Record<string, unknown>) : {};
}

/** Every link of the page, the page's own address and the phones it names, for `env` and its file. */
export function targetsFor(env: Env, file: unknown): Targets {
  const app = appOf(env, file);
  return {
    env,
    site: siteOf(env, file),
    phones: offeredModels(flagsOf(file)),
    app,
    tryIt: new URL(TRY_PATH, app).href,
    desktop: DESKTOP_DOWNLOAD,
    otherDownloads: OTHER_DOWNLOADS,
    source: REPOSITORY,
    licence: LICENCE,
    author: AUTHOR_PAGE,
    vote: VOTE,
    roadmap: ROADMAP,
    dct3: DCT3,
    dct3Author: DCT3_AUTHOR_SOURCE,
  };
}
