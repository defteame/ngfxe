// SPDX-License-Identifier: MPL-2.0
// The page's leaving (./leave.ts): its core ended at every `pagehide` — kept in the back-forward cache or not — and
// nothing asked of it then; a page the browser keeps showing the start, never the failure of the core it ended; a page
// brought back from the cache loaded again.

import { act, screen } from "@testing-library/react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { createMockCore } from "../core/mock";
import { AppProvider } from "../store/context";
import { runningStore, wait } from "../test/harness";
import { App } from "./App";
import { installLeave, showStart } from "./leave";

/** A window as far as the leaving uses it: its events and its location's reload. */
function fakeWindow() {
  const target = new EventTarget();
  const reload = vi.fn();
  return { win: Object.assign(target, { location: { reload } }) as unknown as Window, reload };
}

const transition = (type: string, persisted: boolean) => Object.assign(new Event(type), { persisted });

describe("the page's leaving", () => {
  it("ends the core at pagehide, kept in the back-forward cache or not, once, and shows the start on a kept page", () => {
    for (const persisted of [false, true]) {
      const { win, reload } = fakeWindow();
      const went: string[] = [];
      installLeave(
        win,
        () => went.push("ended"),
        () => went.push("start"),
      );
      win.dispatchEvent(transition("pagehide", persisted));
      expect(went).toEqual(persisted ? ["ended", "start"] : ["ended"]);
      win.dispatchEvent(transition("pagehide", persisted));
      expect(went).toHaveLength(persisted ? 2 : 1);
      expect(reload).not.toHaveBeenCalled();
    }
  });

  it("loads a page brought back from the back-forward cache again, and no other", () => {
    const { win, reload } = fakeWindow();
    installLeave(
      win,
      () => undefined,
      () => undefined,
    );
    win.dispatchEvent(transition("pageshow", false));
    expect(reload).not.toHaveBeenCalled();
    win.dispatchEvent(transition("pagehide", true));
    win.dispatchEvent(transition("pageshow", true));
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("shows the start, not a failure, on a page back from the cache whose load is not answered yet", async () => {
    // the core's end told to the app, as the client tells it (`@ngfxe/core`'s `dispose`)
    const core = createMockCore({ tickMs: 20 });
    const told: ((why: string) => void)[] = [];
    const on = core.on.bind(core);
    vi.spyOn(core, "on").mockImplementation((event, f) => {
      if (event === "dead") told.push(f);
      return on(event, f);
    });
    const h = await runningStore(undefined, { core });
    const at = document.body.appendChild(document.createElement("div"));
    const root = createRoot(at);
    onTestFinished(() => {
      act(() => {
        root.unmount();
      });
      at.remove();
    });
    act(() => {
      root.render(
        <AppProvider store={h.store} core={h.core}>
          <App />
        </AppProvider>,
      );
    });
    expect(await screen.findByRole("application", { name: /the phone/i })).toBeInTheDocument();
    const { win, reload } = fakeWindow();
    installLeave(
      win,
      () => {
        for (const f of told) f("the core was ended");
      },
      () => {
        showStart(root);
      },
    );
    const asStarting = () => {
      expect(at.querySelector('[aria-busy="true"]')).toHaveTextContent("Starting the emulator…");
      expect(screen.queryByRole("application", { name: /the phone/i })).toBeNull();
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(document.body).not.toHaveTextContent("The emulator failed");
    };
    act(() => {
      win.dispatchEvent(transition("pagehide", true));
    });
    expect(told.length).toBeGreaterThan(0);
    asStarting();
    act(() => {
      win.dispatchEvent(transition("pageshow", true));
    });
    expect(reload).toHaveBeenCalledTimes(1);
    // the load on its way, not answered: still the start
    asStarting();
    await act(() => wait(300));
    asStarting();
    // the app it was no longer asks whether to leave the phone
    const leaving = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(leaving);
    expect(leaving.defaultPrevented).toBe(false);
  });

  it("is removed whole", () => {
    const { win, reload } = fakeWindow();
    const end = vi.fn();
    installLeave(win, end, () => undefined)();
    win.dispatchEvent(transition("pagehide", true));
    win.dispatchEvent(transition("pageshow", true));
    expect(end).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
  });
});
