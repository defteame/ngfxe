// SPDX-License-Identifier: MPL-2.0
// The layout model: read of a window's media (each answer its query's), a desktop's where there are none; a provider's
// layout over the page's, whole or in part, nested ones adding to the outer; a turned page on its side; a presentation
// by the layout; the phone query the same as the stylesheet's `phone` variant.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { askFrame, keepFrame, UPRIGHT } from "./frame";
import {
  DensityScope,
  DESKTOP_LAYOUT,
  LayoutProvider,
  QUERIES,
  readLayout,
  sameLayout,
  useLayout,
  usePresentation,
  withLayout,
  type Layout,
} from "./layout";

afterEach(cleanup);

/** A window whose media answer yes to `yes` alone. */
const media = (...yes: string[]) => ({
  matchMedia: (q: string) => ({ matches: yes.includes(q) }) as MediaQueryList,
});

function Show({ out }: { out: Layout[] }) {
  out.push(useLayout());
  return null;
}

describe("readLayout", () => {
  it("reads each answer of its query", () => {
    expect(readLayout(media(QUERIES.compact, QUERIES.fine, QUERIES.hover, QUERIES.landscape))).toEqual(DESKTOP_LAYOUT);
    expect(readLayout(media(QUERIES.coarse, QUERIES.phone))).toEqual({
      density: "comfortable",
      pointer: { fine: false, coarse: true, hover: false },
      viewport: "phone",
      orientation: "portrait",
    });
  });

  it("is a desktop's where the window has no media", () => {
    expect(readLayout({})).toBe(DESKTOP_LAYOUT);
  });
});

describe("a page turned in an upright phone's window", () => {
  const root = document.documentElement;
  const upright = media(QUERIES.coarse, QUERIES.phone);
  let off: (() => void) | null = null;

  beforeEach(() => {
    root.getBoundingClientRect = () => new DOMRect(0, 0, 390, 844);
    for (const [name, value] of [["clientWidth", 390] as const, ["clientHeight", 844] as const])
      Object.defineProperty(root, name, { configurable: true, value });
    vi.stubGlobal("screen", { width: 390, height: 844 });
    vi.stubGlobal("matchMedia", (q: string) => ({
      matches: upright.matchMedia(q).matches,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    off = keepFrame();
  });
  afterEach(() => {
    cleanup();
    askFrame(UPRIGHT);
    off?.();
    vi.unstubAllGlobals();
    root.removeAttribute("style");
    for (const name of ["clientWidth", "clientHeight", "getBoundingClientRect"]) Reflect.deleteProperty(root, name);
  });

  it("is on its side and still a phone's", () => {
    expect(readLayout(upright).orientation).toBe("portrait");
    // the phone alone lies: the page stands
    askFrame({ hold: "right" });
    expect(readLayout(upright).orientation).toBe("portrait");
    askFrame({ hold: "right", turned: true });
    expect(readLayout(upright)).toMatchObject({ viewport: "phone", orientation: "landscape" });
  });

  it("tells its readers as it turns, though no media changes", () => {
    const out: Layout[] = [];
    render(<Show out={out} />);
    expect(out.at(-1)?.orientation).toBe("portrait");
    act(() => {
      askFrame({ hold: "right", turned: true });
    });
    expect(out.at(-1)?.orientation).toBe("landscape");
    act(() => {
      askFrame(UPRIGHT);
    });
    expect(out.at(-1)?.orientation).toBe("portrait");
  });
});

describe("withLayout", () => {
  it("lays a part over a layout, the pointer's fields one by one", () => {
    const l = withLayout(DESKTOP_LAYOUT, { viewport: "phone", pointer: { hover: false } });
    expect(l).toEqual({ ...DESKTOP_LAYOUT, viewport: "phone", pointer: { fine: true, coarse: false, hover: false } });
    expect(sameLayout(withLayout(DESKTOP_LAYOUT, {}), DESKTOP_LAYOUT)).toBe(true);
    expect(sameLayout(l, DESKTOP_LAYOUT)).toBe(false);
  });
});

describe("LayoutProvider", () => {
  it("gives a subtree its layout, nested providers adding to the outer's", () => {
    const out: Layout[] = [];
    const whole: Layout = {
      density: "comfortable",
      pointer: { fine: false, coarse: true, hover: false },
      viewport: "large",
      orientation: "landscape",
    };
    render(
      <LayoutProvider layout={whole}>
        <Show out={out} />
        <LayoutProvider layout={{ viewport: "phone", pointer: { hover: true } }}>
          <Show out={out} />
        </LayoutProvider>
      </LayoutProvider>,
    );
    expect(out[0]).toEqual(whole);
    expect(out[1]).toEqual({ ...whole, viewport: "phone", pointer: { fine: false, coarse: true, hover: true } });
  });

  it("keeps one layout while it says the same", () => {
    const out: Layout[] = [];
    const tree = () => (
      <LayoutProvider layout={{ viewport: "phone" }}>
        <Show out={out} />
      </LayoutProvider>
    );
    const { rerender } = render(tree());
    rerender(tree());
    expect(out).toHaveLength(2);
    expect(out[1]).toBe(out[0]);
  });

  it("is what a density's scope gives (its phone and hover among it)", () => {
    const out: Layout[] = [];
    render(
      <DensityScope density="comfortable" phone hover={false}>
        <Show out={out} />
      </DensityScope>,
    );
    expect(out[0]?.density).toBe("comfortable");
    expect(out[0]?.viewport).toBe("phone");
    expect(out[0]?.pointer.hover).toBe(false);
  });
});

describe("usePresentation", () => {
  function As({ out }: { out: string[] }) {
    out.push(usePresentation(true));
    return null;
  }

  it("is a sheet on a phone's window or under a finger on a window under 1024 px, else a popover", () => {
    const resize = (width: number, height: number) => {
      (
        window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
      ).happyDOM.setViewport({ width, height });
    };
    resize(820, 1180);
    const out: string[] = [];
    render(
      <>
        <LayoutProvider layout={DESKTOP_LAYOUT}>
          <As out={out} />
        </LayoutProvider>
        <LayoutProvider layout={{ ...DESKTOP_LAYOUT, viewport: "phone" }}>
          <As out={out} />
        </LayoutProvider>
        <LayoutProvider layout={{ ...DESKTOP_LAYOUT, pointer: { fine: false, coarse: true, hover: false } }}>
          <As out={out} />
        </LayoutProvider>
      </>,
    );
    expect(out).toEqual(["popover", "sheet", "sheet"]);
    // a large touch screen: a finger's menu anchored at its trigger
    cleanup();
    resize(1440, 900);
    const large: string[] = [];
    render(
      <LayoutProvider layout={{ ...DESKTOP_LAYOUT, pointer: { fine: false, coarse: true, hover: false } }}>
        <As out={large} />
      </LayoutProvider>,
    );
    expect(large).toEqual(["popover"]);
    resize(1024, 768);
  });
});

describe("the phone query", () => {
  it("is the stylesheet's `phone` variant's media query", () => {
    const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
    const m = /@custom-variant phone \{\s*@media ([^{]+?)\s*\{/.exec(sheet);
    expect(m?.[1]).toBe(QUERIES.phone);
  });

  it("is where toasts take a narrow window's layout, not sonner's own 600 px, on an upright phone alone", () => {
    const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8").replace(/\s+/g, " ");
    // no width of its own anywhere in the sheet: every narrow rule is the variant's
    expect(sheet).not.toMatch(/@media[^{]*\(max-width: (?!639\.98px)/);
    // sonner's narrow layout (across the window, at its mobile offsets) under the upright variant, a lane's width kept;
    // a phone turned on its side keeps a larger window's toast
    for (const rule of [
      ".toaster[data-sonner-toaster] { @variant phone-upright { position: fixed;",
      '.toaster[data-sonner-toaster][data-x-position="center"] { @variant phone-upright {',
      ".toaster.toast-lane[data-sonner-toaster] { width: var(--width); }",
      "@custom-variant phone-upright { @media (max-width: 639.98px) and (orientation: portrait), (max-height: 499.98px) and (pointer: coarse) and (orientation: portrait) {",
    ]) {
      expect(sheet).toContain(rule);
    }
  });
});
