// SPDX-License-Identifier: MPL-2.0
// *Try it*'s slice (`tryIt.ts`) over `@ngfxe/core`'s mock and its offer (`MOCK_IMAGES`).

import { FAMILIES } from "@ngfxe/core";
import { MOCK_IMAGES } from "@ngfxe/core/mock";
import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { App } from "../app/App";
import type { ImageOffer, Core } from "../core/types";
import type { TryTable } from "../model/library/tryPhones";
import { ngMock, renderIn, running, started, until, type Harness } from "../test/harness";
import { defaultOptions } from "../model/options/options";
import { serviceOf } from "./tryIt";

const FETCHED: TryTable = { mk: { build: "mock-0020", model: "Mock Phone" } };
const HERE: TryTable = { mk: { build: "mock-0010", model: "Mock Phone" } };
const ABSENT: TryTable = { mk: { build: "nosuch-0100", model: "Mock Phone" } };

/** A family of models still being brought up, and a build of it. */
const FAMILY = FAMILIES[0]?.name ?? "";
const BUILD = FAMILIES[0]?.table.models[0]?.builds[0]?.build ?? "";

/** The mock with a family switch: the families its page offers, each switch asked for, and why one fails. */
function withFamily(offered: string[], why?: string): { core: Core; asked: (string | null)[] } {
  const asked: (string | null)[] = [];
  let family: string | null = null;
  const core: Core = Object.assign(Object.create(ngMock()) as Core, {
    family: () => family,
    families: () => offered,
    setFamily: (f: string | null) => {
      asked.push(f);
      if (why !== undefined) return Promise.reject(new Error(why));
      family = f;
      return Promise.resolve();
    },
  });
  return { core, asked };
}

/** The phone stopped, its files written. */
async function stopped(h: Harness): Promise<void> {
  h.store.getState().stop(true);
  await until(() => h.store.getState().phone === null && !h.store.getState().closing);
}

describe("Try it", () => {
  it("makes the phone of a downloaded image and opens it, then opens that same phone again", async () => {
    const h = await started(undefined, ngMock());
    const before = h.store.getState().library?.phones.length ?? 0;
    const seen: string[] = [];
    const stop = h.store.subscribe((s) => {
      const k = s.tryIt?.stage.kind;
      if (k !== undefined && seen.at(-1) !== k) seen.push(k);
    });
    await h.store.getState().startTry("mk", FETCHED);
    stop();
    await running(h);
    const s = h.store.getState();
    expect(s.tryIt).toBeNull();
    expect(seen).toEqual(["looking", "asking", "downloading", "making", "starting"]);
    expect(s.images.transfers[MOCK_IMAGES.fetch]?.kind).toBe("done");
    const key = s.phone?.key ?? "";
    const card = s.library?.phones.find((p) => p.key === key);
    // the app's defaults for a new phone of a pre-built image: its name, the image it is made of
    expect(card).toMatchObject({ image: "dies/mock-0020/r3/final.nor", name: "Mock Phone V 00.10" });
    expect(s.library?.phones.length).toBe(before + 1);
    expect(h.deps.stored.get("ngfxe.try.mk")).toBe(key);

    // later: that same phone, nothing downloaded or made — opened from the library as listed, which is not listed again
    // (a phone a page left a moment ago is one that starts: its memory is never an empty file, and the next page waits
    // for its files itself)
    await stopped(h);
    const asked = vi.spyOn(h.core, "makePhone");
    const listed = vi.spyOn(h.core, "refresh");
    await h.store.getState().startTry("mk", FETCHED);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(key);
    expect(h.store.getState().library?.phones.length).toBe(before + 1);
    expect(asked).not.toHaveBeenCalled();
    expect(listed).not.toHaveBeenCalled();
  });

  it("makes the phone of an image already here without downloading it", async () => {
    const h = await started(undefined, ngMock());
    const fetched = vi.spyOn(h.core as Core & { fetchImage: NonNullable<Core["fetchImage"]> }, "fetchImage");
    await h.store.getState().startTry("mk", HERE);
    await running(h);
    expect(fetched).not.toHaveBeenCalled();
    const key = h.store.getState().phone?.key ?? "";
    expect(h.store.getState().library?.phones.find((p) => p.key === key)?.image).toBe("mock:phone");
  });

  it("makes its phone with a new phone's defaults, never the options a phone last used", async () => {
    const h = await started(undefined, ngMock());
    const lib = h.store.getState().library;
    if (!lib) throw new Error("no library");
    // the launcher's memory of a phone used last, none of a new phone's defaults
    act(() => {
      h.store.setState({ library: { ...lib, defaults: { ...lib.defaults, sound: false, scale: 3, sim: "none" } } });
    });
    const made = vi.spyOn(h.core, "makePhone");
    await h.store.getState().startTry("mk", HERE);
    await running(h);
    const d = defaultOptions();
    expect(made.mock.calls[0]?.[2]).toMatchObject({ sound: d.sound, scale: d.scale, sim: d.sim });
  });

  it("says when the image service has no image of the build, and Go to Home goes Home", async () => {
    const h = await started(undefined, ngMock());
    renderIn(h, <App />);
    await act(() => h.store.getState().startTry("mk", ABSENT));
    expect(h.store.getState().tryIt?.stage).toEqual({ kind: "failed", failure: { kind: "none" } });
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("The Mock Phone isn't ready to try yet");
    expect(screen.queryByRole("button", { name: /Try again/ })).toBeNull();
    // the way out has the keyboard: Enter takes it
    const home = screen.getByRole("button", { name: /Go to Home/ });
    expect(document.activeElement).toBe(home);
    await userEvent.click(home);
    expect(h.store.getState().tryIt).toBeNull();
    expect(h.store.getState().route).toBe("home");
    await screen.findByRole("list", { name: "Start new" });
  });

  it("says an id it does not know, before anything is asked", async () => {
    const h = await started(undefined, ngMock());
    const listed = vi.spyOn(h.store.getState(), "listImages");
    await h.store.getState().startTry("9999");
    expect(h.store.getState().tryIt).toMatchObject({
      id: "9999",
      model: null,
      stage: { failure: { kind: "unknown" } },
    });
    expect(listed).not.toHaveBeenCalled();
  });

  it("loads the module of a family offered apart before it asks the registry, and says the phone is early", async () => {
    const { core, asked } = withFamily([FAMILY]);
    const h = await started(undefined, core);
    renderIn(h, <App />);
    let early = false;
    const listed: (string | null)[] = [];
    const real = h.store.getState();
    h.store.setState({
      listImages: () => {
        listed.push(h.store.getState().family);
        early ||= document.querySelector("[data-try] [data-early]") !== null;
        return real.listImages();
      },
    });
    await act(() => h.store.getState().startTry("fam", { fam: { build: BUILD, model: "Mock Phone" } }));
    expect(asked).toEqual([FAMILY]);
    expect(new Set(listed)).toEqual(new Set([FAMILY]));
    expect(early).toBe(true);
    // the mock's registry has no image of it
    expect(h.store.getState().tryIt).toMatchObject({ early: true, stage: { failure: { kind: "none" } } });
    // again: the module runs already
    await act(() => h.store.getState().startTry("fam", { fam: { build: BUILD, model: "Mock Phone" } }));
    expect(asked).toEqual([FAMILY]);
  });

  it("knows no id of a family the page does not offer, and says why its module did not load", async () => {
    const none = withFamily([]);
    const h = await started(undefined, none.core);
    await h.store.getState().startTry("fam", { fam: { build: BUILD, model: "Mock Phone" } });
    expect(h.store.getState().tryIt).toEqual({
      id: "fam",
      model: null,
      early: false,
      stage: { kind: "failed", failure: { kind: "unknown" } },
    });
    expect(none.asked).toEqual([]);

    const broken = withFamily([FAMILY], "the file did not come");
    const b = await started(undefined, broken.core);
    await b.store.getState().startTry("fam", { fam: { build: BUILD, model: "Mock Phone" } });
    expect(b.store.getState().tryIt?.stage).toMatchObject({ kind: "failed", failure: { kind: "make" } });
    expect(JSON.stringify(b.store.getState().tryIt?.stage)).toContain("the file did not come");
  });

  it("says a service that did not answer, and Try again tries again", async () => {
    const down: ImageOffer = {
      server: "",
      source: "",
      made: "",
      summary: "",
      error: "the server answered 503",
      groups: [],
    };
    const core = ngMock() as Core & { catalog: NonNullable<Core["catalog"]> };
    const real = core.catalog.bind(core);
    core.catalog = () => Promise.resolve(down);
    const h = await started(undefined, core);
    renderIn(h, <App />);
    await act(() => h.store.getState().startTry("mk", FETCHED));
    expect(h.store.getState().tryIt?.stage).toEqual({
      kind: "failed",
      failure: { kind: "unavailable", why: "the server answered 503" },
    });
    expect((await screen.findByRole("alert")).textContent).toContain("Can't get the Mock Phone right now");
    // the service back: the next try gets there (the button tries the app's own table; the store's own here)
    expect(screen.getByRole("button", { name: /Try again/ })).toBeTruthy();
    core.catalog = real;
    await act(() => h.store.getState().startTry("mk", FETCHED));
    await running(h);
  });

  it("says a download that failed in its words", async () => {
    const core = ngMock() as Core & { fetchImage: NonNullable<Core["fetchImage"]> };
    core.fetchImage = () => Promise.reject(new Error("the server answered 500"));
    const h = await started(undefined, core);
    await h.store.getState().startTry("mk", FETCHED);
    expect(h.store.getState().tryIt?.stage).toEqual({
      kind: "failed",
      failure: { kind: "download", why: "the server answered 500" },
    });
  });

  it("shows where it is while it works, and Cancel goes Home", async () => {
    const h = await started(undefined, ngMock());
    renderIn(h, <App />);
    let going: Promise<void> = Promise.resolve();
    act(() => {
      going = h.store.getState().startTry("mk", FETCHED);
    });
    await screen.findByRole("heading", { name: "Getting your Mock Phone ready" });
    await userEvent.click(screen.getByRole("button", { name: /Cancel/ }));
    await act(() => going);
    expect(h.store.getState().tryIt).toBeNull();
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().route).toBe("home");
  });

  it("reads a site with no manifest as a service with no image yet", () => {
    const images = { shown: false, loading: false, catalog: null, transfers: {}, then: {} };
    const answered = (status: number) => ({ ...images, error: `…: the server answered ${status}`, status });
    expect(serviceOf({ images: answered(404) })).toEqual({ kind: "listed", rows: [] });
    expect(serviceOf({ images: answered(500) })).toMatchObject({ kind: "failed" });
    expect(serviceOf({ images: { ...images, error: "the network", status: null } })).toMatchObject({
      kind: "failed",
    });
    expect(serviceOf({ images: { ...images, error: null, status: null } })).toEqual({ kind: "none" });
  });
});
