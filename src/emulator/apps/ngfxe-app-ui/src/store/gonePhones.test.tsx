// SPDX-License-Identifier: MPL-2.0
// The phones whose files the browser deleted (./gonePhones.ts): told from a listing with none of the noted ones and
// their folders gone, never from a phone a person deleted or files that could not be read; and Home's note of them,
// which stands until it is closed.

import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "../app/App";
import type { Library } from "../core/types";
import { createMockCore, type MockOptions } from "../core/mock";
import { fakeDeps, renderIn, toastSaid, until, type FakeDeps, type Harness } from "../test/harness";
import { phoneNotes, PHONES_KEY } from "./gonePhones";
import { createAppStore } from "./store";

const listing = (names: string[], busy = false) =>
  ({ busy, phones: names.map((name) => ({ key: `phone:${name}`, name })) }) as unknown as Library;

/** The note in a browser's preferences; `gone`: whether the phones' folders are. */
function noted(
  { prefs } = fakeDeps(),
  gone: (keys: readonly string[]) => Promise<boolean> = () => Promise.resolve(true),
) {
  const n = { said: [] as string[], asked: 0, prefs, ...phoneNotes(prefs, ask, say) };
  function ask(keys: readonly string[]) {
    n.asked++;
    return gone(keys);
  }
  function say(names: string[]) {
    n.said = names;
  }
  return n;
}

describe("the note of the listed phones", () => {
  it("names them once none is listed and their folders are gone, over a reload, until it is closed", async () => {
    const deps = fakeDeps();
    const n = noted(deps);
    await n.listed(listing(["A", "B"]));
    expect(n.said).toEqual([]);
    expect(n.asked).toBe(0);
    await n.listed(listing([]));
    expect(n.said).toEqual(["A", "B"]);
    // the page loaded again, a phone made meanwhile
    const later = noted(deps);
    await later.listed(listing(["C"]));
    expect(later.said).toEqual(["A", "B"]);
    // and that one lost too
    await later.listed(listing([]));
    expect(later.said).toEqual(["A", "B", "C"]);
    later.closed();
    expect(later.said).toEqual([]);
    const last = noted(deps);
    await last.listed(listing([]));
    expect(last.said).toEqual([]);
  });

  it("names them where a new phone was made before the list was read again", async () => {
    const n = noted();
    await n.listed(listing(["A"]));
    await n.listed(listing(["New"]));
    expect(n.said).toEqual(["A"]);
  });

  it("keeps a phone's name while its files are deleted one by one, its record before its folder", async () => {
    const n = noted();
    const phone = (name: string) => ({ busy: false, phones: [{ key: "phone:nokia-1", name }] }) as unknown as Library;
    await n.listed(phone("Nokia 1"));
    // a name a person gave is noted; the folder's, all the core has without the record, is not
    await n.listed(phone("My phone"));
    await n.listed(phone("nokia-1"));
    await n.listed(listing([]));
    expect(n.said).toEqual(["My phone"]);
    // a phone that never had another is called by its folder
    n.closed();
    await n.listed(phone("nokia-1"));
    await n.listed(listing([]));
    expect(n.said).toEqual(["nokia-1"]);
  });

  it("names none that a person deleted, nor one of several that is no longer listed", async () => {
    const n = noted();
    await n.listed(listing(["A", "B"]));
    n.deleted("phone:A");
    await n.listed(listing(["B"]));
    n.deleted("phone:B");
    await n.listed(listing([]));
    expect(n.said).toEqual([]);
    await n.listed(listing(["A", "B"]));
    // *Clear all data…*
    n.deleted();
    await n.listed(listing([]));
    expect(n.said).toEqual([]);
    await n.listed(listing(["C", "D"]));
    await n.listed(listing(["D"]));
    expect(n.said).toEqual([]);
  });

  it("says nothing where the folders are there or cannot be read, and keeps the note", async () => {
    let gone = false;
    const n = noted(fakeDeps(), () => Promise.resolve(gone));
    await n.listed(listing(["A"]));
    await n.listed(listing([], true));
    expect(n.asked).toBe(0);
    await n.listed(listing([]));
    expect(n.said).toEqual([]);
    gone = true;
    await n.listed(listing([]));
    expect(n.said).toEqual(["A"]);
  });

  it("goes by the latest listing, and by what a person deleted while the folders were looked at", async () => {
    const answers: ((gone: boolean) => void)[] = [];
    const n = noted(fakeDeps(), () => new Promise((ok) => answers.push(ok)));
    await n.listed(listing(["A", "B"]));
    const first = n.listed(listing([]));
    const second = n.listed(listing(["A", "B"]));
    answers[0]?.(true);
    await Promise.all([first, second]);
    expect(n.said).toEqual([]);
    const third = n.listed(listing([]));
    n.deleted("phone:A");
    answers[1]?.(true);
    await third;
    expect(n.said).toEqual(["B"]);
  });

  it("reads a note it cannot make sense of as none", async () => {
    const deps = fakeDeps();
    for (const text of ["", "null", "[]", '{"phones":[1,{"key":"a"}],"gone":[2]}']) {
      deps.stored.set(PHONES_KEY, text);
      const n = noted(deps);
      await n.listed(listing([]));
      expect(n.said).toEqual([]);
    }
  });
});

const WORDS = /^The browser deleted the files of /;

/** Home over a browser that noted `names`, on the demo core. */
async function home(names: string[], opts: MockOptions): Promise<Harness & { deps: FakeDeps }> {
  const deps = fakeDeps();
  const phones = names.map((name) => ({ key: `phone:${name}`, name }));
  deps.stored.set(PHONES_KEY, JSON.stringify({ phones, gone: [] }));
  const core = createMockCore({ tickMs: 20, ...opts });
  const store = createAppStore(core, { ...deps, foldersGone: () => Promise.resolve(true) });
  const h = { core, store, deps };
  await store.getState().start();
  renderIn(h, <App />);
  return h;
}

describe("Home's note of the phones whose files the browser deleted", () => {
  it("names them, says why and how one comes back, and goes at its ×", async () => {
    const h = await home(["Nokia 6230", "Everyday phone"], { storage: "gone" });
    const words = await screen.findByText(WORDS);
    expect(words).toHaveTextContent(
      "The browser deleted the files of Nokia 6230 and Everyday phone. It does that when the disk is full. " +
        "A phone you exported can be imported again.",
    );
    const note = words.closest<HTMLElement>("[data-gone-phones]");
    if (note === null) throw new Error("no note");
    await userEvent.click(within(note).getByRole("button", { name: "Import phone instance…" }));
    expect(h.deps.picked).toEqual(["instance"]);
    await userEvent.click(within(note).getByRole("button", { name: "Close the note about the deleted phones" }));
    expect(screen.queryByText(WORDS)).toBeNull();
    expect(JSON.parse(h.deps.stored.get(PHONES_KEY) ?? "")).toEqual({ phones: [], gone: [] });
  });

  it("counts those past the third", async () => {
    await home(["A", "B", "C", "D", "E"], { storage: "gone" });
    expect(await screen.findByText(WORDS)).toHaveTextContent("the files of A, B, C and 2 more.");
  });

  it("is of phones kept in the browser's files alone", async () => {
    const h = await home(["Nokia 6230"], { noPhones: true });
    h.store.getState().refresh();
    await until(() => !h.store.getState().scanning);
    expect(screen.queryByText(WORDS)).toBeNull();
  });

  it("stands beside the answer to a Start of such a phone", async () => {
    const h = await home(["Nokia 6230"], { storage: "gone" });
    await screen.findByText(WORDS);
    await h.store.getState().powerOn("phone:Nokia 6230");
    expect(h.store.getState().phone).toBeNull();
    expect(toastSaid("This phone is gone: its files were deleted")).toBeDefined();
  });
});
