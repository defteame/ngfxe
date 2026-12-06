// SPDX-License-Identifier: MPL-2.0
// Tests that kept values, and the compare set, are shared across simulated tabs, with storage and without.
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { type Store, type Tab, createStore } from "./storage.ts";
import { browserStore, forgetStored, useCompare } from "../../store/prefs.ts";

/** The page's keys' prefix (store/prefs.ts). */
const PREFIX = "ngfxe.catalog.";

/** Simulated tabs over one storage. Without storage (site data blocked) a read finds nothing and a write keeps nothing,
 *  as in the kit's guarded storage. */
function browser({ storage = true }: { storage?: boolean } = {}) {
  const items = new Map<string, string>();
  const ears = new Map<number, (key: string | null, raw: string | null) => void>();
  const others = (me: number, key: string | null, raw: string | null) => {
    for (const [who, heard] of ears) if (who !== me) heard(key, raw);
  };
  const tab = (me: number): Tab => ({
    storage: {
      get: (key) => (storage ? (items.get(key) ?? null) : null),
      set: (key, value) => {
        if (!storage) return;
        items.set(key, value);
        others(me, key, value);
      },
    },
    listen: (heard) => {
      ears.set(me, heard);
    },
  });
  return { items, tab, others };
}

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  forgetStored();
});

describe("a value kept in the browser, across its tabs", () => {
  it("written in one tab, is read in the other at once, and the other's watchers are told", () => {
    const { tab, items } = browser();
    const one = createStore(tab(1), PREFIX);
    const two = createStore(tab(2), PREFIX);
    let told = 0;
    two.subscribe(() => told++);
    expect(two.read("compare", [])).toEqual([]);
    one.write("compare", ["ZA-1"]);
    expect(items.get("ngfxe.catalog.compare")).toBe('["ZA-1"]');
    expect(two.read("compare", [])).toEqual(["ZA-1"]);
    expect(told).toBe(1);
  });

  it("with no storage, lasts for the tab's session; and a value removed, or every value cleared, is read again", () => {
    const { tab, others } = browser({ storage: false });
    const one = createStore(tab(1), PREFIX);
    const two = createStore(tab(2), PREFIX);
    two.subscribe(() => undefined);
    one.write("thumb", "xl");
    expect(one.read("thumb", "m")).toBe("xl");
    expect(two.read("thumb", "m")).toBe("m");
    two.write("thumb", "xl");
    // one key cleared by another page of the site, then every key: back to the default
    others(1, "ngfxe.catalog.thumb", null);
    expect(two.read("thumb", "m")).toBe("m");
    two.write("views.products", ["mine"]);
    others(1, null, null);
    expect(two.read("views.products", [])).toEqual([]);
    // another app's key is ignored
    let told = 0;
    two.subscribe(() => told++);
    others(1, "another.app", "1");
    expect(told).toBe(0);
  });

  it("the browser's own: another tab's `storage` event is heard", async () => {
    let told = 0;
    const stop = browserStore.subscribe(() => told++);
    try {
      expect(browserStore.read("compare", [])).toEqual([]);
      window.localStorage.setItem("ngfxe.catalog.compare", '["ZA-1","ZA-3"]');
      await act(async () => {
        window.dispatchEvent(
          new StorageEvent("storage", { key: "ngfxe.catalog.compare", newValue: '["ZA-1","ZA-3"]' }),
        );
        await Promise.resolve();
      });
      expect(browserStore.read("compare", [])).toEqual(["ZA-1", "ZA-3"]);
      expect(told).toBeGreaterThan(0);
    } finally {
      stop();
    }
  });
});

/** A tab's page showing the compare set, with buttons that tick, move and clear. */
function Basket({ store, name }: { store: Store; name: string }): ReactNode {
  const compare = useCompare(store);
  return (
    <section aria-label={name}>
      <output data-testid={`${name}-set`}>{compare.ids.join(",")}</output>
      {["ZA-1", "ZA-3", "YA-100"].map((id) => (
        <button key={id} type="button" onClick={() => compare.toggle(id)}>
          {`tick ${id} in ${name}`}
        </button>
      ))}
      <button type="button" onClick={() => compare.move(compare.ids.length - 1, 0)}>
        {`last first in ${name}`}
      </button>
      <button type="button" onClick={compare.clear}>
        {`clear in ${name}`}
      </button>
    </section>
  );
}

describe("the compare's set in two tabs", () => {
  it("ticked, moved and cleared in one, shows in the other at once", async () => {
    const user = userEvent.setup();
    const { tab } = browser();
    const one = createStore(tab(1), PREFIX);
    const two = createStore(tab(2), PREFIX);
    render(
      <>
        <Basket store={one} name="one" />
        <Basket store={two} name="two" />
      </>,
    );
    const set = (name: string) => screen.getByTestId(`${name}-set`).textContent;
    await user.click(screen.getByRole("button", { name: "tick ZA-1 in one" }));
    expect(set("two")).toBe("ZA-1");
    await user.click(screen.getByRole("button", { name: "tick ZA-3 in two" }));
    await user.click(screen.getByRole("button", { name: "tick YA-100 in two" }));
    expect(set("one")).toBe("ZA-1,ZA-3,YA-100");
    // the order is the compare page's columns: moved in one tab, the other follows
    await user.click(screen.getByRole("button", { name: "last first in one" }));
    expect(set("two")).toBe("YA-100,ZA-1,ZA-3");
    // unticked in the other
    await user.click(screen.getByRole("button", { name: "tick ZA-1 in two" }));
    expect(set("one")).toBe("YA-100,ZA-3");
    await user.click(screen.getByRole("button", { name: "clear in one" }));
    expect(set("two")).toBe("");
  });
});
