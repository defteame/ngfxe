// SPDX-License-Identifier: MPL-2.0
// The windows of the running phone's page whose scripts load the first time they open: the button that asked for one
// keeps the keyboard while it loads. As the window closes the phone has it where a pointer asked, the button where a
// key did. In a file of its own: none has been open here before.

import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";

import { windowComing } from "../features/chrome";
import type { AppState } from "../store/state";
import { runningPhone } from "../test/app";

const buttons: HTMLElement[] = [];

afterEach(() => {
  for (const b of buttons.splice(0)) b.remove();
});

/** A button of the page that does `work`, clicked with the mouse or a finger, or worked with a key, up to where a
 *  browser takes the next key. */
async function clicked(work: () => void, key = false): Promise<HTMLElement> {
  const b = document.createElement("button");
  b.addEventListener("click", work);
  document.body.append(b);
  buttons.push(b);
  b.focus();
  if (key) fireEvent.keyDown(b, { key: "Enter" });
  else fireEvent.pointerDown(b);
  fireEvent.click(b, { detail: key ? 0 : 1 });
  await Promise.resolve();
  return b;
}

/** Each window: how it is asked for and closed, and whether it gives the keyboard back to the button a key
 *  worked (else to the phone). */
const WINDOWS: Record<string, { ask: (s: AppState) => void; close: (s: AppState) => void; back: boolean }> = {
  credits: {
    ask: (s) => {
      s.openDialog("credits");
    },
    close: (s) => {
      s.closeDialog();
    },
    back: true,
  },
  guide: {
    ask: (s) => {
      s.openDialog("guide");
    },
    close: (s) => {
      s.closeDialog();
    },
    back: true,
  },
  privacy: {
    ask: (s) => {
      s.openDialog("privacy");
    },
    close: (s) => {
      s.closeDialog();
    },
    back: true,
  },
  sync: {
    ask: (s) => {
      s.openDialog("sync");
    },
    close: (s) => {
      s.closeDialog();
    },
    back: false,
  },
  "all content": {
    ask: (s) => {
      s.showExport("");
    },
    close: (s) => {
      s.showExport(null);
    },
    back: true,
  },
  "phone instance": {
    ask: (s) => {
      s.showInstance("");
    },
    close: (s) => {
      s.showInstance(null);
    },
    back: true,
  },
};

it("leave the keyboard at the button that asked for one until it is there, then give it to the phone, or back after a key", async () => {
  const h = await runningPhone();
  const phone = screen.getByRole("application");
  for (const [name, { ask, close, back }] of Object.entries(WINDOWS)) {
    const b = await clicked(() => {
      ask(h.store.getState());
    });
    // (Privacy is put on the page ahead of its first opening, so it may be there at once)
    if (name !== "privacy" || windowComing()) {
      expect(windowComing(), name).toBe(true);
      expect(document.activeElement, name).toBe(b);
    }
    await screen.findByRole("dialog");
    expect(windowComing(), name).toBe(false);
    act(() => {
      close(h.store.getState());
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog"), name).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement, name).toBe(phone);
    });
    const k = await clicked(() => {
      ask(h.store.getState());
    }, true);
    await screen.findByRole("dialog");
    act(() => {
      close(h.store.getState());
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog"), name).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement, name).toBe(back ? k : phone);
    });
  }
  // a button that asks for no window hands the keyboard over at once
  await clicked(() => undefined);
  expect(document.activeElement).toBe(phone);
});
