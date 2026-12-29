// SPDX-License-Identifier: MPL-2.0
// The page as its shell lays it out (`./shell.ts`), and the provider (`./ShellProvider.tsx`): a change of shell waits
// while an overlay of the page's own is open, never for a modal dialog; what the bars hold follows the window at once.

import { act, cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ENV_QUERIES, fingerOnly as mediaFingerOnly, type MediaHost } from "@ngfxe/ui-kit/env";
import { DESKTOP_LAYOUT, LayoutProvider, type Layout } from "@ngfxe/ui-kit/layout";
import { overlayRef } from "@ngfxe/ui-kit/overlay";

import {
  barShape,
  barsOf,
  fingerOnly,
  panelWidth,
  phoneShaped,
  shellLayout,
  shellOf,
  widePanel,
  type ShellLayout,
} from "./shell";
import { ShellProvider, useShellLayout } from "./ShellProvider";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const PHONE: Layout = {
  density: "comfortable",
  pointer: { fine: false, coarse: true, hover: false },
  viewport: "phone",
  orientation: "portrait",
};
const TABLET: Layout = { ...PHONE, viewport: "large" };
/** A touch-only PC: a finger alone on a large window. */
const TOUCH_PC: Layout = { ...TABLET, orientation: "landscape" };

describe("the shell", () => {
  it("is the phone's on a phone's window, the tablet's under a finger alone, else the desktop's", () => {
    expect(shellOf(PHONE, "web")).toBe("phone");
    expect(shellOf(TABLET, "web")).toBe("tablet");
    expect(shellOf(DESKTOP_LAYOUT, "web")).toBe("desktop");
    // a tablet with a trackpad: a pointer that hovers
    expect(shellOf({ ...TABLET, pointer: { ...TABLET.pointer, hover: true } }, "web")).toBe("desktop");
    // a density chosen lays out the rail and the panel, never the shell: the pointer chooses it
    expect(shellOf({ ...TABLET, density: "compact" }, "web")).toBe("tablet");
    expect(shellOf({ ...DESKTOP_LAYOUT, density: "comfortable" }, "web")).toBe("desktop");
  });

  it("is always the desktop's in the desktop app's window, whatever the pointer says", () => {
    expect(shellOf(TOUCH_PC, "desktop")).toBe("desktop");
    expect(shellOf(PHONE, "desktop")).toBe("desktop");
    expect(shellLayout(TOUCH_PC, { width: 1280, height: 800 }, "desktop")).toMatchObject({
      shell: "desktop",
      menu: "dock",
      phoneWindow: false,
      turned: false,
    });
  });
});

describe("the shell's layout", () => {
  it("has the menu a sheet in the phone's shell, docked, a rail or a sheet by the window elsewhere", () => {
    const phone = shellLayout(PHONE, { width: 390, height: 844 }, "web");
    expect(phone).toMatchObject({ shell: "phone", menu: "sheet", phoneWindow: true, turned: false, coarse: true });
    // a phone's shell on a window over 1024 px wide (a short one under a finger): its menu is still the sheet
    expect(shellLayout({ ...PHONE, orientation: "landscape" }, { width: 1100, height: 450 }, "web")).toMatchObject({
      menu: "sheet",
      turned: true,
    });
    expect(shellLayout(DESKTOP_LAYOUT, { width: 1440, height: 900 }, "web").menu).toBe("dock");
    expect(shellLayout(DESKTOP_LAYOUT, { width: 800, height: 900 }, "web").menu).toBe("rail");
    expect(shellLayout(DESKTOP_LAYOUT, { width: 800, height: 450 }, "web").menu).toBe("sheet");
  });

  it("widens the panel under the comfortable density from 1280 px, under either from 1440 px", () => {
    expect(shellLayout(TOUCH_PC, { width: 1280, height: 800 }, "web").widePanel).toBe(true);
    expect(shellLayout(TOUCH_PC, { width: 1279, height: 800 }, "web").widePanel).toBe(false);
    expect(shellLayout(DESKTOP_LAYOUT, { width: 1920, height: 1080 }, "web").widePanel).toBe(true);
    expect(shellLayout(DESKTOP_LAYOUT, { width: 1439, height: 900 }, "web").widePanel).toBe(false);
    expect([widePanel("comfortable", 1440), widePanel("compact", 1440), widePanel("comfortable", 1024)]).toEqual([
      true,
      true,
      false,
    ]);
    expect(panelWidth(true)).toBe("var(--chrome-panel-wide)");
    expect(panelWidth(false)).toBe("var(--chrome-panel)");
  });

  it("holds in its bars what the window's width leaves room for", () => {
    const l = shellLayout(DESKTOP_LAYOUT, { width: 1000, height: 700 }, "web");
    expect(l.bar).toEqual(barShape(1000));
  });

  it("knows the edge of the glass a phone's bar lies on: the page's width, or its height on a page on its side", () => {
    expect(shellLayout(PHONE, { width: 390, height: 844 }, "web").barEdge).toBe(390);
    const turned = { ...PHONE, orientation: "landscape" as const };
    expect(shellLayout(turned, { width: 734, height: 343 }, "web").barEdge).toBe(343);
  });

  it("says a phone-shaped window (the layout model's class) whatever the host and the shell drawn", () => {
    expect(phoneShaped(PHONE)).toBe(true);
    expect(phoneShaped(TABLET)).toBe(false);
    expect(shellLayout(PHONE, { width: 390, height: 844 }, "desktop")).toMatchObject({
      shell: "desktop",
      phoneShaped: true,
    });
    expect(shellLayout(PHONE, { width: 390, height: 844 }, "web", "desktop").phoneShaped).toBe(true);
    expect(shellLayout(TOUCH_PC, { width: 1366, height: 650 }, "web").phoneShaped).toBe(false);
  });

  it("is drawn in the shell given where that is not yet the one asked for", () => {
    expect(shellLayout(PHONE, { width: 390, height: 844 }, "web", "desktop")).toMatchObject({
      shell: "desktop",
      phoneWindow: false,
    });
  });
});

describe("a finger alone", () => {
  it("is what the kit's env adapter says of the same pointers, for every pointer", () => {
    for (const fine of [false, true])
      for (const coarse of [false, true])
        for (const hover of [false, true]) {
          const media: MediaHost = {
            matchMedia: (q: string) =>
              ({
                matches: q === ENV_QUERIES.fingerOnly ? coarse && !hover : q === ENV_QUERIES.fine && fine,
              }) as MediaQueryList,
          };
          expect(fingerOnly({ fine, coarse, hover }), JSON.stringify({ fine, coarse, hover })).toBe(
            mediaFingerOnly(media),
          );
        }
  });
});

describe("the bars", () => {
  const ALL = [false, true] as const;
  const SAID = [null, false, true] as const;

  it("by one rule: as they were left on a page of its own, else hidden until the arrow brings them", () => {
    for (const shell of ["desktop", "tablet", "phone"] as const)
      for (const full of ALL)
        for (const lying of shell === "phone" ? ALL : [false])
          for (const collapsed of ALL)
            for (const said of SAID) {
              const phone = shell === "phone";
              const { shown, arrow, kept, quiet } = barsOf(shell, { full, lying, said, collapsed });
              const ask = JSON.stringify({ shell, full, lying, said, collapsed });
              const alone = full || lying;
              expect(shown, ask).toBe(alone ? said === true : !phone || !collapsed);
              // the arrow wherever bars can be hidden, and what it says kept where the page is as it always is
              expect(arrow, ask).toBe(phone || full);
              expect(kept, ask).toBe(!alone);
              // a notice waits only while the phone has the screen to itself
              expect(quiet, ask).toBe(alone && !shown);
            }
  });

  it("never leave a page without them and without the arrow", () => {
    for (const shell of ["desktop", "tablet", "phone"] as const)
      for (const full of ALL)
        for (const lying of ALL)
          for (const collapsed of ALL)
            for (const said of SAID) {
              const { shown, arrow } = barsOf(shell, { full, lying: lying && shell === "phone", said, collapsed });
              expect(shown || arrow).toBe(true);
            }
  });
});

describe("the shell's provider", () => {
  function Read({ out }: { out: ShellLayout[] }) {
    out.push(useShellLayout());
    return null;
  }

  const page = (layout: Layout, out: ShellLayout[]) => (
    <LayoutProvider layout={layout}>
      <ShellProvider host="web">
        <Read out={out} />
      </ShellProvider>
    </LayoutProvider>
  );

  it("gives its parts the page's layout", () => {
    const out: ShellLayout[] = [];
    render(page(TABLET, out));
    expect(out.at(-1)?.shell).toBe("tablet");
  });

  it("waits with a change of shell while an overlay is open, and makes it once that is gone", () => {
    vi.useFakeTimers();
    const out: ShellLayout[] = [];
    const { rerender } = render(page(DESKTOP_LAYOUT, out));
    const menu = document.createElement("div");
    const gone = overlayRef("menu")(menu);
    rerender(page(PHONE, out));
    expect(out.at(-1)?.shell).toBe("desktop");
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(out.at(-1)?.shell).toBe("desktop");
    if (typeof gone === "function") gone();
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(out.at(-1)?.shell).toBe("phone");
  });

  it("makes a change of shell at once under a modal dialog, which stands apart from the shell (a phone's width under Storage…)", () => {
    vi.useFakeTimers();
    const out: ShellLayout[] = [];
    const { rerender } = render(page(DESKTOP_LAYOUT, out));
    const dialog = document.createElement("div");
    const gone = overlayRef("dialog")(dialog);
    rerender(page(PHONE, out));
    // the phone's shell behind the dialog at once, as a page opened at that width has it: no desktop's top bar cut
    expect(out.at(-1)?.shell).toBe("phone");
    if (typeof gone === "function") gone();
    // a field with the keyboard still holds it (a keyboard coming up)
    const field = document.createElement("input");
    document.body.append(field);
    field.focus();
    rerender(page(DESKTOP_LAYOUT, out));
    expect(out.at(-1)?.shell).toBe("phone");
    field.blur();
    field.remove();
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(out.at(-1)?.shell).toBe("desktop");
  });

  it("is the page's own outside a provider", () => {
    const out: ShellLayout[] = [];
    render(
      <LayoutProvider layout={PHONE}>
        <Read out={out} />
      </LayoutProvider>,
    );
    expect(out.at(-1)?.shell).toBe("phone");
  });
});
