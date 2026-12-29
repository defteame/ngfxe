// SPDX-License-Identifier: MPL-2.0
// The windows of the running phone's page whose scripts load the first time they open: the button that asked for one
// keeps the keyboard while it loads, and has it back as the window closes. In a file of its own: none has been open
// here before.

import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";

import { windowComing } from "../features/chrome";
import type { AppState } from "../store/state";
import { runningPhone } from "../test/app";

const buttons: HTMLElement[] = [];

afterEach(() => {
  for (const b of buttons.splice(0)) b.remove();
});

/** A click of the mouse or a finger on a button of the page that does `work`, up to where a browser takes the next
 *  key. */
async function clicked(work: () => void): Promise<HTMLElement> {
  const b = document.createElement("button");
  b.addEventListener("click", work);
  document.body.append(b);
  buttons.push(b);
  b.focus();
  fireEvent.click(b, { detail: 1 });
  await Promise.resolve();
  return b;
}

/** Each window: how it is asked for and closed, and whether it gives the keyboard back to the button (else to the
 *  phone). */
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

it("leave the keyboard at the button that asked for one until it is there, and give it back there", async () => {
  const h = await runningPhone();
  const phone = screen.getByRole("application");
  for (const [name, { ask, close, back }] of Object.entries(WINDOWS)) {
    const b = await clicked(() => {
      ask(h.store.getState());
    });
    expect(windowComing(), name).toBe(true);
    expect(document.activeElement, name).toBe(b);
    await screen.findByRole("dialog");
    expect(windowComing(), name).toBe(false);
    act(() => {
      close(h.store.getState());
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog"), name).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement, name).toBe(back ? b : phone);
    });
  }
  // a button that asks for no window hands the keyboard over at once
  await clicked(() => undefined);
  expect(document.activeElement).toBe(phone);
});
