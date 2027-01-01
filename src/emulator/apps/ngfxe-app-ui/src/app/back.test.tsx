// SPDX-License-Identifier: MPL-2.0
// Android's Back in the Android app: what it does where, and the page's words to the shell and back.

import { act, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { overlayOpen } from "@ngfxe/ui-kit/overlay";

import { modelPage, runningPhone } from "../test/app";
import { backDoes } from "./back";

const shell = { said: [] as string[], onmessage: null as ((ev: { data: unknown }) => void) | null };
const back = () => {
  act(() => {
    shell.onmessage?.({ data: "!back" });
  });
};
/** The page's last word on whose Back is. */
const whose = () => shell.said.filter((w) => w.startsWith("!back")).at(-1);

beforeEach(() => {
  shell.said = [];
  shell.onmessage = null;
  vi.stubGlobal(
    "ngfxeShell",
    Object.assign(shell, {
      postMessage: (word: string) => {
        shell.said.push(word);
      },
    }),
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
});

describe("Android's Back", () => {
  it("closes an overlay first, then leads to the start page, and never touches a running phone", () => {
    expect(backDoes({ overlay: true, route: "home", running: true })).toBe("overlay");
    expect(backDoes({ overlay: false, route: "model", running: false })).toBe("home");
    expect(backDoes({ overlay: false, route: "skins", running: false })).toBe("home");
    expect(backDoes({ overlay: false, route: "skin-editor", running: false })).toBe("skins");
    expect(backDoes({ overlay: false, route: "home", running: false })).toBe("away");
    expect(backDoes({ overlay: false, route: "home", running: true })).toBe("away");
    expect(backDoes({ overlay: false, route: "model", running: true })).toBe("away");
  });

  it("goes from a phone's page to the start page, and is Android's own there", async () => {
    const { h } = await modelPage();
    // the start page first, then the phone's
    expect(shell.said.filter((w) => w.startsWith("!back"))).toEqual(["!back away", "!back page"]);
    back();
    expect(h.store.getState().route).toBe("home");
    expect(whose()).toBe("!back away");
    // one that comes late has nothing left to close
    back();
    expect(h.store.getState().route).toBe("home");
  });

  it("closes an open menu over a running phone, and the phone runs on", async () => {
    const h = await runningPhone("dies/ab12-0100/r3/final.nor");
    expect(whose()).toBe("!back away");
    act(() => {
      h.store.getState().setPalette(true);
    });
    await screen.findByRole("dialog");
    expect(whose()).toBe("!back page");
    back();
    await waitFor(() => {
      expect(overlayOpen()).toBe(false);
    });
    expect(whose()).toBe("!back away");
    expect(h.store.getState().phone).not.toBeNull();
  });
});
