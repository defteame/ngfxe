// SPDX-License-Identifier: MPL-2.0
// Home's card of the Android app's speed: in that app alone, first of the notes, saying that phones may be slow there;
// closed for good by its button, and remembered.

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ANDROID_SHELL } from "@ngfxe/host-web/transport";
import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import { SPEED_CLOSE, SPEED_TITLE, SPEED_WORDS } from "../../model/speed/words";
import { VOTE_QUESTION } from "../../model/vote/words";
import { SPEED_CARD_KEY } from "../../store/speedCard";
import { createAppStore } from "../../store/store";
import { fakeDeps, renderIn, type Harness } from "../../test/harness";
import { SpeedCard } from "./SpeedCard";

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

describe("Home's card of the Android app's speed", () => {
  it("stands first in the Android app, before the vote's card, and says that phones may be slow", async () => {
    vi.stubGlobal(ANDROID_SHELL, { postMessage: vi.fn(), addEventListener: vi.fn() });
    renderIn(await withPrefs({}), <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    const card = screen.getByRole("region", { name: SPEED_TITLE });
    expect(card).toHaveTextContent(`${SPEED_TITLE}${SPEED_WORDS}`);
    expect(card.nextElementSibling).toBe(screen.getByRole("region", { name: VOTE_QUESTION }));
    expect(card.previousElementSibling).toBeNull();
  });

  it("has a × of its own name, as every note of the page", async () => {
    vi.stubGlobal(ANDROID_SHELL, { postMessage: vi.fn(), addEventListener: vi.fn() });
    const h = await withPrefs({});
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    act(() => {
      h.store.getState().setBanner("Something was said.");
    });
    const closing = screen.getAllByRole("button", { name: /^Close/ }).map((b) => b.getAttribute("aria-label"));
    expect(closing).toEqual(["Close the message", "Close the note about speed", "Close the note about the vote"]);
  });

  it("is in no browser", async () => {
    renderIn(await withPrefs({}), <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    expect(screen.queryByRole("region", { name: SPEED_TITLE })).toBeNull();
  });

  it("is closed for good by its button: noted in the preferences, not shown again", async () => {
    vi.stubGlobal(ANDROID_SHELL, {});
    const h = await withPrefs({});
    const { unmount } = renderIn(h, <SpeedCard />);
    const card = screen.getByRole("region", { name: SPEED_TITLE });
    await userEvent.setup().click(within(card).getByRole("button", { name: SPEED_CLOSE }));
    expect(screen.queryByRole("region", { name: SPEED_TITLE })).toBeNull();
    expect(h.deps.stored.get(SPEED_CARD_KEY)).toBe("closed");
    unmount();
    renderIn(await withPrefs(Object.fromEntries(h.deps.stored)), <SpeedCard />);
    expect(screen.queryByRole("region", { name: SPEED_TITLE })).toBeNull();
  });
});
