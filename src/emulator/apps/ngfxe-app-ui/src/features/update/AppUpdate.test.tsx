// SPDX-License-Identifier: MPL-2.0
// The Android app's word of a newer version: a quiet notice on Home and never over a running phone, the file in the
// person's browser, *Later*; and *Check now* in the Settings menu, which says what it came to.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ANDROID_SHELL } from "@ngfxe/host-web/transport";
import type { UpdateAsk, UpdateStatus } from "@ngfxe/host-web/update";

import { modelPage, runningPhone } from "../../test/app";

const shell = vi.hoisted(() => ({
  asked: [] as unknown[],
  tell: (_: unknown): void => undefined,
  answer: (_: unknown): unknown => null,
}));

vi.mock("../../core/update", async () => {
  const { createUpdates } = await import("@ngfxe/host-web/update");
  return {
    updates: createUpdates({
      watch: (tell) => {
        shell.tell = tell;
        return Promise.resolve(null);
      },
      ask: (a) => {
        shell.asked.push(a);
        return Promise.resolve(shell.answer(a));
      },
    }),
  };
});

const idle: UpdateStatus = {
  current: "0.5.0",
  check: true,
  dismissed: null,
  updated: null,
  failed: null,
  answer: null,
  phase: { state: "idle" },
};
const newer: UpdateStatus = {
  ...idle,
  phase: {
    state: "available",
    version: "0.5.1",
    page: "https://github.com/defteame/ngfxe/releases/tag/v0.5.1",
    size: 58_000_000,
    manual: "browser",
  },
};
const TITLE = "ngfxe 0.5.1 for Android is available";
const tell = (s: UpdateStatus) => {
  act(() => {
    shell.tell(s);
  });
};

beforeEach(() => {
  vi.stubGlobal(ANDROID_SHELL, { postMessage: () => undefined, onmessage: null });
  shell.asked = [];
  shell.answer = () => idle;
  shell.tell(idle);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

/** *Check now* in the Settings menu: the shell first says that it asks, then what came of it. */
async function checkNow(user: ReturnType<typeof userEvent.setup>, then: UpdateStatus) {
  shell.answer = () => ({ ...idle, phase: { state: "checking" } });
  await user.click(screen.getByRole("button", { name: "Settings" }));
  await user.click(await screen.findByRole("menuitem", { name: /Check now/ }));
  await waitFor(() => {
    expect(shell.asked).toContainEqual({ do: "now" } satisfies UpdateAsk);
  });
  tell(then);
}

describe("the Android app's updates", () => {
  it("are offered on Home: the file in the browser, or later", async () => {
    await modelPage();
    expect(screen.queryByRole("status", { name: TITLE })).toBeNull();
    shell.answer = () => newer;
    tell(newer);
    const notice = screen.getByRole("status", { name: TITLE });
    const user = userEvent.setup();
    await user.click(within(notice).getByRole("button", { name: "Download" }));
    expect(shell.asked).toEqual([{ do: "download" }]);
    shell.answer = () => ({ ...newer, dismissed: "0.5.1" });
    await user.click(within(notice).getByRole("button", { name: "Later" }));
    expect(shell.asked.at(-1)).toEqual({ do: "dismiss", version: "0.5.1" });
    await waitFor(() => {
      expect(screen.queryByRole("status", { name: TITLE })).toBeNull();
    });
  });

  it("never lie over a running phone", async () => {
    const h = await runningPhone();
    tell(newer);
    expect(screen.queryByRole("status", { name: TITLE })).toBeNull();
    act(() => {
      h.store.getState().stop(true);
    });
    expect(await screen.findByRole("status", { name: TITLE })).toBeTruthy();
  });

  it("are looked for when a person asks, who is told what came of it", async () => {
    const { user } = await modelPage();
    await checkNow(user, { ...idle, answer: "newest" });
    expect(await screen.findByText("ngfxe 0.5.0 is the newest version")).toBeTruthy();
    await checkNow(user, { ...idle, answer: "none" });
    expect(await screen.findByText("GitHub didn't answer. Try again later.")).toBeTruthy();
    await checkNow(user, newer);
    expect(await screen.findByRole("status", { name: TITLE })).toBeTruthy();
    // what the check before came to is no longer said beside it
    await waitFor(() => {
      expect(screen.queryByText("GitHub didn't answer. Try again later.")).toBeNull();
    });
  });
});
