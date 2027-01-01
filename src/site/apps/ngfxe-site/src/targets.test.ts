// SPDX-License-Identifier: MPL-2.0
// @vitest-environment node
// Where the landing page's links go (`targets.ts`): each environment of `deploy/env/` read as the build reads it (the
// origin its file names as `app`, or the preview's app for local), the site's own address, the environment chosen by
// the build's mode or `NGFXE_ENV`, and a hosted file without its app or its site, or a value that is no origin,
// refused.

import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { DCT3_EMULATOR, DCT3_SOURCE, PHONE_VOTE, ROADMAP_URL } from "@ngfxe/brand/project";
import { ALL_DOWNLOADS, DESKTOP_DOWNLOAD, LICENCE, REPOSITORY, WINDOWS_PORTABLE } from "./release";
import { appOf, ENVS, envOf, LOCAL_APP, siteOf, targetsFor, type Env } from "./targets";

/** An environment's file as the build reads it. */
function envFile(env: Env): unknown {
  return JSON.parse(readFileSync(new URL(`../../../../../deploy/env/${env}.json`, import.meta.url), "utf8"));
}

describe("the landing page's links", () => {
  it("go to each environment's app, Try it to its 6220, and the same downloads and source everywhere", () => {
    for (const env of ENVS) {
      const t = targetsFor(env, envFile(env));
      const app = appOf(env, envFile(env));
      expect(t).toEqual({
        env,
        site: siteOf(env, envFile(env)),
        app,
        tryIt: `${app}try/6220`,
        downloads: [
          {
            id: "windows",
            href: "https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-windows-x64-portable.zip",
            on: "other",
          },
          // releases of its own, named by their tag
          {
            id: "android",
            href: "https://github.com/defteame/ngfxe/releases/download/android-v0.5.1/ngfxe-android.apk",
            on: "android",
          },
        ],
        allDownloads: "https://github.com/defteame/ngfxe/releases/latest",
        source: "https://github.com/defteame/ngfxe",
        licence: "https://github.com/defteame/ngfxe/blob/main/LICENSE",
        // who made ngfxe: the foot's credit
        author: "https://github.com/defteame",
        // the vote for the next phone and the roadmap: the addresses the app's Help opens too
        vote: PHONE_VOTE,
        roadmap: ROADMAP_URL,
        // the DCT-3 emulator, as the app's top bars link it, and its author's source
        dct3: DCT3_EMULATOR,
        dct3Author: DCT3_SOURCE,
      });
    }
    // what each environment's file says: the hosted apps' own origins, and locally the preview's app
    expect(targetsFor("dev", envFile("dev")).tryIt).toBe("https://app-dev.ngfxe.com/try/6220");
    expect(targetsFor("prod", envFile("prod")).tryIt).toBe("https://app.ngfxe.com/try/6220");
    expect(targetsFor("prod", envFile("prod")).app).toBe("https://app.ngfxe.com/");
    expect(targetsFor("local", envFile("local")).tryIt).toBe("http://127.0.0.1:8431/app/try/6220");
  });

  it("take the app's origin an environment's file names; the local one's, where it names none, the preview's", () => {
    expect(appOf("prod", { app: "https://app.example.org" })).toBe("https://app.example.org/");
    expect(appOf("local", { app: "http://127.0.0.1:9000" })).toBe("http://127.0.0.1:9000/");
    expect(appOf("local", { schema: "ngfxe.env/1" })).toBe(LOCAL_APP);
    expect(LOCAL_APP).toBe("http://127.0.0.1:8431/app/");
    const file = { app: "https://app.example.org", site: "https://example.org" };
    expect(targetsFor("prod", file).tryIt).toBe("https://app.example.org/try/6220");
    // a hosted environment names its app, as an origin
    expect(() => appOf("dev", { schema: "ngfxe.env/1" })).toThrow(/names no app/);
    for (const bad of [
      42,
      "app.example.org",
      "ftp://app.example.org",
      "https://app.example.org/app/",
      "https://app.example.org/?x=1",
      "https://app.example.org/#x",
      "https://a@b",
    ]) {
      expect(() => appOf("prod", { app: bad })).toThrow(/app/);
    }
  });

  it("say where the site itself is as its environment's file does; the local one has no address", () => {
    expect(siteOf("prod", envFile("prod"))).toBe("https://ngfxe.com/");
    expect(siteOf("dev", envFile("dev"))).toBe("https://dev.ngfxe.com/");
    expect(siteOf("local", envFile("local"))).toBeNull();
    expect(() => siteOf("prod", { app: "https://app.example.org" })).toThrow(/names no site/);
    expect(() => siteOf("prod", { site: "https://example.org/x" })).toThrow(/site/);
  });

  it("are built for the mode's environment, else NGFXE_ENV's, else the local one", () => {
    expect(envOf("dev", undefined)).toBe("dev");
    expect(envOf("prod", "dev")).toBe("prod");
    expect(envOf("production", "prod")).toBe("prod");
    expect(envOf("development", undefined)).toBe("local");
    expect(envOf("production", "")).toBe("local");
    expect(() => envOf("production", "staging")).toThrow(/local, dev or prod/);
  });

  it("name the releases' files as the desktop app's release publishes them", () => {
    expect(REPOSITORY).toBe("https://github.com/defteame/ngfxe");
    expect(WINDOWS_PORTABLE).toBe("ngfxe-windows-x64-portable.zip");
    expect(DESKTOP_DOWNLOAD).toBe(`${REPOSITORY}/releases/latest/download/${WINDOWS_PORTABLE}`);
    expect(ALL_DOWNLOADS).toBe(`${REPOSITORY}/releases/latest`);
    expect(LICENCE).toBe(`${REPOSITORY}/blob/main/LICENSE`);
  });
});
