// SPDX-License-Identifier: MPL-2.0
// The pictures of a phone's positions: the next one's got ahead and there with the first frame of its position, one
// still on its way waited for with the phone as it stood, and nothing got ahead for a phone of one position.

import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../../app/App";
import { createMockCore } from "../../../core/mock";
import type { Core, Skin } from "../../../core/types";
import { AppProvider } from "../../../store/context";
import { advance, freeze, onTestsClock, runningOn, settled } from "../../../test/clock";
import { renderIn, started, type Harness } from "../../../test/harness";
import { photoSkin } from "../../../test/skins";
import { LONGEST_MS, usePicture } from "./pictures";

onTestsClock();

const TWO = "dies/ef56-0100/r1/final.nor";
const ONE = "dies/cd34-0200/r1/final.nor";

/** The demo's phone `key` on the page, its pictures given by `give` (their addresses, or never). */
async function shown(
  key: string,
  give: (file: string, url: Promise<string | null>) => Promise<string | null> = (_, url) => url,
): Promise<{ h: Harness; asked: string[] }> {
  const core: Core = createMockCore({ tickMs: 20, skins: "poses" });
  const own = core.skinUrl.bind(core);
  const asked: string[] = [];
  vi.spyOn(core, "skinUrl").mockImplementation((skin, picture) => {
    asked.push(picture.file);
    return give(picture.file, own(skin, picture));
  });
  const h = await started({ tickMs: 20 }, core);
  renderIn(h, <App />);
  freeze();
  // of the phone's page alone: Home shows pictures of its own
  asked.length = 0;
  await settled(() => h.store.getState().powerOn(key));
  await runningOn(h);
  await advance(0);
  return { h, asked };
}

/** The picture painted, by its address; none: null. */
const painted = () => document.querySelector<HTMLImageElement>("img.photoImg")?.src ?? null;

/** The lid's edge on the picture shown, and what a press there does. */
const edge = () => {
  const el = document.querySelector<HTMLButtonElement>("[data-lid-edge] button");
  if (el === null) throw new Error("no edge");
  return el;
};

/** The phone moved by its picture, and nothing more: no promise settled, no timer run. */
function move(name: string): void {
  expect(edge()).toHaveAccessibleName(name);
  act(() => {
    edge().click();
  });
}

describe("the pictures of a phone of two positions", () => {
  it("has the next position's there with its first frame", async () => {
    const { h, asked } = await shown(TWO);
    expect(asked).toHaveLength(2);
    const closed = painted();
    expect(closed).not.toBeNull();
    move("Open lid");
    expect(h.store.getState().phone?.pose).toBe(1);
    expect(edge()).toHaveAccessibleName("Close lid");
    expect(painted()).not.toBeNull();
    expect(painted()).not.toBe(closed);
    // each asked for once, whichever way the phone goes
    move("Close lid");
    expect(painted()).toBe(closed);
    expect(asked).toHaveLength(2);
  });

  it("stays as it stood while the next position's is on its way", async () => {
    let come: () => void = () => undefined;
    let first: string | null = null;
    const { h } = await shown(TWO, (file, url) => {
      first ??= file;
      return file === first ? url : new Promise((ok) => (come = () => void url.then(ok)));
    });
    const closed = painted();
    move("Open lid");
    expect(h.store.getState().phone?.pose).toBe(1);
    expect(painted()).toBe(closed);
    expect(edge()).toHaveAccessibleName("Open lid");
    come();
    await advance(0);
    expect(painted()).not.toBeNull();
    expect(painted()).not.toBe(closed);
    expect(edge()).toHaveAccessibleName("Close lid");
  });

  it("waits for it no longer than that, and shows the position without", async () => {
    let first: string | null = null;
    await shown(TWO, (file, url) => {
      first ??= file;
      return file === first ? url : new Promise(() => undefined);
    });
    move("Open lid");
    await advance(LONGEST_MS - 50);
    expect(edge()).toHaveAccessibleName("Open lid");
    await advance(100);
    expect(edge()).toHaveAccessibleName("Close lid");
    expect(painted()).toBeNull();
  });

  it("leaves the look shown until another's picture is there", async () => {
    const h = await started({ tickMs: 20 });
    const look = (id: string) => ({ ...photoSkin([60, 90], [0, 0, 60, 90], [10, 10, 40, 40]), package: id });
    let come: (url: string) => void = () => undefined;
    vi.spyOn(h.core, "skinUrl").mockImplementation((skin) =>
      skin.package === "one" ? Promise.resolve("one.svg") : new Promise((ok) => (come = ok)),
    );
    const failed = { current: vi.fn() };
    const { result, rerender } = renderHook((skin: Skin) => usePicture(skin, skin.views[0], failed), {
      initialProps: look("one"),
      wrapper: ({ children }) => (
        <AppProvider store={h.store} core={h.core}>
          {children}
        </AppProvider>
      ),
    });
    expect(result.current).toBeNull();
    await waitFor(() => {
      expect(result.current).toBe("one.svg");
    });
    rerender(look("two"));
    await act(() => Promise.resolve());
    expect(result.current).toBe("one.svg");
    come("two.svg");
    await waitFor(() => {
      expect(result.current).toBe("two.svg");
    });
    expect(failed.current).not.toHaveBeenCalled();
  });

  it("gets nothing ahead for a phone of one position", async () => {
    const { asked } = await shown(ONE);
    expect(painted()).not.toBeNull();
    expect(asked).toHaveLength(1);
  });
});
