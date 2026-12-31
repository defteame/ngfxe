// SPDX-License-Identifier: MPL-2.0
// Home's card of the Android app's early version: in that app alone, first of the notes, saying that it may be slow;
// closed for good by its button, and remembered.

import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ANDROID_SHELL } from "@ngfxe/host-web/transport";
import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import { EARLY_CLOSE, EARLY_TITLE, EARLY_WORDS } from "../../model/early/words";
import { VOTE_QUESTION } from "../../model/vote/words";
import { EARLY_CARD_KEY } from "../../store/earlyCard";
import { createAppStore } from "../../store/store";
import { fakeDeps, renderIn, type Harness } from "../../test/harness";
import { EarlyCard } from "./EarlyCard";

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A started store over this device's kept preferences. */
async function withPrefs(prefs: Record<string, string>): Promise<Harness> {
  const deps = fakeDeps({ fresh: true });
  for (const [k, v] of Object.entries(prefs)) deps.stored.set(k, v);
  const core = createMockCore({ tickMs: 20 });
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { core, store, deps };
}

describe("Home's card of the Android app's early version", () => {
  it("stands first in the Android app, before the vote's card, and says that it may be slow", async () => {
    vi.stubGlobal(ANDROID_SHELL, { postMessage: vi.fn(), addEventListener: vi.fn() });
    renderIn(await withPrefs({}), <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    const card = screen.getByRole("region", { name: EARLY_TITLE });
    expect(card).toHaveTextContent(`${EARLY_TITLE}${EARLY_WORDS}`);
    expect(card.nextElementSibling).toBe(screen.getByRole("region", { name: VOTE_QUESTION }));
    expect(card.previousElementSibling).toBeNull();
  });

  it("is in no browser", async () => {
    renderIn(await withPrefs({}), <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    expect(screen.queryByRole("region", { name: EARLY_TITLE })).toBeNull();
  });

  it("is closed for good by its button: noted in the preferences, not shown again", async () => {
    vi.stubGlobal(ANDROID_SHELL, {});
    const h = await withPrefs({});
    const { unmount } = renderIn(h, <EarlyCard />);
    const card = screen.getByRole("region", { name: EARLY_TITLE });
    await userEvent.setup().click(within(card).getByRole("button", { name: EARLY_CLOSE }));
    expect(screen.queryByRole("region", { name: EARLY_TITLE })).toBeNull();
    expect(h.deps.stored.get(EARLY_CARD_KEY)).toBe("closed");
    unmount();
    renderIn(await withPrefs(Object.fromEntries(h.deps.stored)), <EarlyCard />);
    expect(screen.queryByRole("region", { name: EARLY_TITLE })).toBeNull();
  });
});
