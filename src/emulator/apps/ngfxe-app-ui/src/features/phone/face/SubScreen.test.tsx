// SPDX-License-Identifier: MPL-2.0
// Another of the phone's displays: its own canvas at the display's pixels, given to a core that draws it and taken back
// when it goes; on a core that draws only the main display, marked as not drawn. The demo core draws the two-pose
// phone's sub display.

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../../../core/mock";
import type { Core } from "../../../core/types";
import { renderIn, started } from "../../../test/harness";
import { SubScreen } from "./SubScreen";

const SUB = { display: 1, id: "sub", size: { w: 96, h: 64 }, box: { x: 10, y: 20, w: 58, h: 38 }, rotate: 0, dim: 100 };

describe("another of the phone's displays", () => {
  it("is a canvas of the display's own pixels in its place, given to the core and taken back as it goes", async () => {
    const h = await started();
    const taken = vi.fn();
    const attach = vi.fn((_display: number, _canvas: HTMLCanvasElement) => taken);
    const core: Core = { ...h.core, attachSubDisplay: attach };
    const view = renderIn({ ...h, core }, <SubScreen {...SUB} />);
    const canvas = view.getByRole("img", { name: "The phone's sub display" });
    expect(canvas).toBeInstanceOf(HTMLCanvasElement);
    expect([(canvas as HTMLCanvasElement).width, (canvas as HTMLCanvasElement).height]).toEqual([96, 64]);
    const place = view.container.querySelector<HTMLElement>('[data-sub-display="sub"]');
    expect([place?.style.left, place?.style.top, place?.style.width, place?.style.height]).toEqual([
      "10px",
      "20px",
      "58px",
      "38px",
    ]);
    expect(attach).toHaveBeenCalledWith(1, canvas);
    expect(taken).not.toHaveBeenCalled();
    // drawn smaller than its 96 by 64 pixels (58 by 38): filtered, never a pixel row left out
    expect((canvas as HTMLCanvasElement).style.imageRendering).toBe("auto");
    view.unmount();
    expect(taken).toHaveBeenCalledTimes(1);
  });

  it("draws each pixel as its nearest where the display is drawn at its pixels or larger", async () => {
    const h = await started();
    const core: Core = { ...h.core, attachSubDisplay: () => () => undefined };
    const sub = () => view.getByRole("img", { name: "The phone's sub display" }) as HTMLCanvasElement;
    // its own size
    let view = renderIn({ ...h, core }, <SubScreen {...SUB} box={{ x: 10, y: 20, w: 96, h: 64 }} />);
    expect(sub().style.imageRendering).toBe("");
    view.unmount();
    // 58 by 38 on a screen of two device pixels a pixel: 116 by 76 of them
    const was = window.devicePixelRatio;
    Object.defineProperty(window, "devicePixelRatio", { value: 2, configurable: true });
    try {
      view = renderIn({ ...h, core }, <SubScreen {...SUB} />);
      expect(sub().style.imageRendering).toBe("");
      view.unmount();
    } finally {
      Object.defineProperty(window, "devicePixelRatio", { value: was, configurable: true });
    }
  });

  it("is marked as not drawn, and says so, on a core that draws the main display alone", async () => {
    const h = await started();
    const core: Core = { ...h.core };
    delete core.attachSubDisplay;
    const view = renderIn({ ...h, core }, <SubScreen {...SUB} />);
    const mark = view.getByRole("img", {
      name: "The sub display (not drawn)",
    });
    expect(mark.dataset.drawn).toBe("false");
    expect(view.container.querySelector("canvas")).toBeNull();
  });

  it("is drawn by the demo core at the display's size on the two-pose phone, and let go when taken back", async () => {
    const core = createMockCore({ skins: "poses" });
    await core.open("phone:two-pose", { ...DEFAULT_OPTIONS });
    const canvas = document.createElement("canvas");
    const off = core.attachSubDisplay?.(1, canvas);
    expect([canvas.width, canvas.height]).toEqual([96, 64]);
    off?.();
    // taken back: a new size of the canvas is the page's to keep
    canvas.width = 5;
    core.attachSubDisplay?.(1, document.createElement("canvas"));
    expect(canvas.width).toBe(5);
    core.closePhone();
  });
});
