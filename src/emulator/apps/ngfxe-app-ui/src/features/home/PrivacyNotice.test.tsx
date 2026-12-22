// SPDX-License-Identifier: MPL-2.0
// Home's privacy notice in the UI kit's `privacy` words: one sentence, what uses a server, where the browser has
// ngfxe's gateway; nothing of one without it but the flash images; none in the desktop app. Short, it never folds.

import { screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { EnvFile } from "@ngfxe/core";
import { ANDROID_CORE, ANDROID_SHELL } from "@ngfxe/host-web/transport";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { shortNotice } from "../../model/privacy/notice";
import { resolveFlags, setPage } from "../../core/flags";
import { privacyPlace } from "../../model/privacy/place";
import { seenKey } from "../../model/privacy/seen";
import { createMockCore } from "../../core/mock";
import { createAppStore } from "../../store/store";
import { fakeDeps, renderIn, type Harness } from "../../test/harness";
import { PrivacyNotice, SEEN_AFTER_MS } from "./PrivacyNotice";

const hosted: EnvFile = {
  schema: "ngfxe.env/1",
  env: "prod",
  public: false,
  overrides: "listed",
  internet: { relay: "https://gw.ngfxe.com/api/internet/v1", wire: 1, cookie: "__Secure-ngfxe_code_prod" },
};

afterEach(() => {
  setPage(null, resolveFlags("", null, null));
  delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
});

/** A started store over this browser's kept preferences. */
async function withPrefs(prefs: Record<string, string>): Promise<Harness> {
  const deps = fakeDeps({ fresh: true });
  for (const [k, v] of Object.entries(prefs)) deps.stored.set(k, v);
  const core = createMockCore({ tickMs: 20 });
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { core, store, deps };
}

const notice = (h: Harness) =>
  renderIn(
    h,
    <TooltipProvider>
      <PrivacyNotice />
    </TooltipProvider>,
  );

describe("Home's privacy notice", () => {
  it("in a browser with ngfxe's gateway: its one sentence, plain, nothing to fold, and noted seen", async () => {
    setPage(hosted, resolveFlags("", hosted, null));
    const h = await withPrefs({});
    notice(h);
    const region = screen.getByRole("region", { name: "Privacy" });
    expect(region).toHaveAttribute("data-privacy", "web");
    expect(region).toHaveTextContent(
      "Privacyngfxe runs entirely in this browser; a server is used only for the phone's internet, flash image " +
        "downloads and anonymous counts you turn on.",
    );
    expect(region).toHaveTextContent(`Privacy${shortNotice("web", true)}`);
    // no fold: no button at all, no longer words behind it
    expect(screen.queryAllByRole("button")).toHaveLength(0);
    expect(region).not.toHaveTextContent("ngfxe's gateway");
    // held to a reading measure, no word alone on its last line
    expect(region.querySelector("p")).toHaveClass("max-w-prose", "text-pretty");
    // shown (a moment): seen on Home
    await waitFor(() => {
      expect(h.deps.stored.get(seenKey("home"))).toBe("seen");
    });
    // nothing kept of a fold
    expect([...h.deps.stored.keys()].filter((k) => k.includes("collapsed"))).toEqual([]);
  });

  it("names only what the page can send: no counts where the gateway's address offers none", async () => {
    // a gateway for the phone's internet whose address is not ngfxe's route: no counts offered, none named
    const other: EnvFile = {
      ...hosted,
      internet: { relay: "https://relay.example.org/internet", wire: 1, cookie: "__Secure-ngfxe_code_prod" },
    };
    setPage(other, resolveFlags("", other, null));
    const h = await withPrefs({});
    notice(h);
    const region = screen.getByRole("region", { name: "Privacy" });
    expect(region).toHaveAttribute("data-privacy", "web");
    expect(region).toHaveTextContent(`Privacy${shortNotice("web", false)}`);
    expect(region.textContent).not.toMatch(/counts/);
  });

  it("is no notice seen when Home is drawn an instant on the way to a phone (a Try it link)", async () => {
    setPage(hosted, resolveFlags("", hosted, null));
    const h = await withPrefs({});
    const { unmount } = notice(h);
    unmount();
    await new Promise((ok) => setTimeout(ok, SEEN_AFTER_MS + 100));
    expect(h.deps.stored.get(seenKey("home"))).toBeUndefined();
  });

  it("in a browser without a gateway, nothing of one; in the desktop app, none at all (and nothing noted)", async () => {
    const h = await withPrefs({});
    const { unmount } = notice(h);
    const region = screen.getByRole("region", { name: "Privacy" });
    expect(region).toHaveAttribute("data-privacy", "local");
    expect(region).toHaveTextContent(`Privacy${shortNotice("local", false)}`);
    expect(region.textContent).not.toMatch(/gateway|internet|counts/);
    unmount();
    expect(privacyPlace(true, true)).toBe("desktop");
    expect(privacyPlace(false, true)).toBe("web");
    expect(privacyPlace(false, false)).toBe("local");
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const d = await withPrefs({});
    const { container } = notice(d);
    expect(container.querySelector("[data-privacy]")).toBeNull();
    expect(screen.queryByRole("region", { name: "Privacy" })).toBeNull();
    expect(d.deps.stored.get(seenKey("home"))).toBeUndefined();
  });

  it("in the Android app, over either core: none, as in the desktop app", async () => {
    try {
      vi.stubGlobal(ANDROID_SHELL, {});
      expect(privacyPlace()).toBe("android-page");
      vi.stubGlobal(ANDROID_CORE, {});
      expect(privacyPlace()).toBe("android");
      const { container } = notice(await withPrefs({}));
      expect(container.querySelector("[data-privacy]")).toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
