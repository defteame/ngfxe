// SPDX-License-Identifier: MPL-2.0
// The appearance applied (`./ThemeProvider.tsx`) and the theme's values read back (`./tokens.ts`): mode and hue from a
// store or the provider, kept; the density chosen or the device's; a development build's theme on the root once its
// stylesheet has arrived; the browser bars' colour following the mode; a token cached until the mode changes; lengths
// and durations as numbers.

import { act, render } from "@testing-library/react";
import { useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { readLayout, useLayout } from "./layout";
import { REGISTRY_HOOK } from "./theme";
import { ThemeProvider, useTheme, type ThemeState, type ThemeStorage } from "./ThemeProvider";
import { invalidateTokens, parseLength, readToken, readTokens, tokenMs, onTokens } from "./tokens";

/** A stand-in for the theme's stylesheet: its background and a few tokens in both modes. */
const SHEET = `
:root { --background: oklch(0.99 0 0); --chrome-top-bar: 3rem; --dur-panel: 200ms; }
:root[data-mode="dark"] { --background: oklch(0.165 0 0); }
`;

function storageOf(kept = new Map<string, string>()): ThemeStorage & { kept: Map<string, string> } {
  return {
    kept,
    get: (k) => kept.get(k) ?? null,
    set: (k, v) => {
      kept.set(k, v);
    },
  };
}

/** What the provider gave at its last render. */
const last: { state: ThemeState | null } = { state: null };
function Probe() {
  const state = useTheme();
  useEffect(() => {
    last.state = state;
  });
  return null;
}

const flush = () => act(() => new Promise<void>((ok) => setTimeout(ok, 10)));

beforeEach(() => {
  document.head.innerHTML = `<meta name="theme-color" content="#000000"><style>${SHEET}</style>`;
  const root = document.documentElement;
  for (const a of ["data-mode", "data-hue", "data-density", "data-ui-theme"]) root.removeAttribute(a);
  invalidateTokens();
});

afterEach(() => {
  Reflect.deleteProperty(globalThis, REGISTRY_HOOK);
  last.state = null;
});

describe("the theme's provider", () => {
  it("puts a store's mode and hue on the root and asks the store to change them", async () => {
    const onMode = vi.fn();
    const onHue = vi.fn();
    const storage = storageOf();
    const r = render(
      <ThemeProvider mode="dark" hue="rose" onMode={onMode} onHue={onHue} storage={storage}>
        <Probe />
      </ThemeProvider>,
    );
    expect(document.documentElement.dataset).toMatchObject({ mode: "dark", hue: "rose" });
    act(() => {
      last.state?.setMode("light");
      last.state?.setHue("amber");
    });
    expect(onMode).toHaveBeenCalledWith("light");
    expect(onHue).toHaveBeenCalledWith("amber");
    // the store keeps them, not the provider
    expect(storage.kept.size).toBe(0);
    r.rerender(
      <ThemeProvider mode="light" hue="amber" onMode={onMode} onHue={onHue} storage={storage}>
        <Probe />
      </ThemeProvider>,
    );
    await flush();
    expect(document.documentElement.dataset).toMatchObject({ mode: "light", hue: "amber" });
  });

  it("keeps its own mode, hue and density where no store holds them; the device's density is no attribute", async () => {
    const storage = storageOf(new Map([["ngfxe.mode", "light"]]));
    render(
      <ThemeProvider storage={storage}>
        <Probe />
      </ThemeProvider>,
    );
    // no hue chosen: the theme's own (its `--hue-default`), and no attribute on the page
    expect(last.state).toMatchObject({
      mode: "light",
      hue: "blue",
      hueChosen: false,
      density: "auto",
      theme: "default",
      themes: [],
    });
    expect(document.documentElement.dataset.hue).toBeUndefined();
    act(() => {
      last.state?.setMode("system");
      last.state?.setDensity("compact");
    });
    await flush();
    expect(document.documentElement.dataset).toMatchObject({ mode: "system", density: "compact" });
    expect([...storage.kept]).toEqual([
      ["ngfxe.mode", "system"],
      ["ngfxe.density", "compact"],
    ]);
    act(() => {
      last.state?.setDensity("auto");
    });
    await flush();
    expect(document.documentElement.dataset.density).toBeUndefined();
  });

  it("lays the page out for a density chosen, not the window's, and keeps the page mounted as it changes", async () => {
    const seen: string[] = [];
    let mounts = 0;
    function LayoutProbe() {
      const { density } = useLayout();
      useEffect(() => {
        mounts++;
      }, []);
      useEffect(() => {
        seen.push(density);
      }, [density]);
      return null;
    }
    const own = readLayout().density;
    const other = own === "compact" ? "comfortable" : "compact";
    render(
      <ThemeProvider storage={storageOf()}>
        <Probe />
        <LayoutProbe />
      </ThemeProvider>,
    );
    act(() => {
      last.state?.setDensity(other);
    });
    await flush();
    act(() => {
      last.state?.setDensity("auto");
    });
    await flush();
    // the window's own, the one chosen, the window's again: the layout model says what the tokens draw
    expect(seen).toEqual([own, other, own]);
    expect(mounts).toBe(1);
  });

  it("shows the theme's own hue where none was chosen, and a chosen one over it", async () => {
    const style = document.createElement("style");
    style.textContent = ":root { --hue-default: amber; }";
    document.head.append(style);
    try {
      invalidateTokens();
      const storage = storageOf();
      render(
        <ThemeProvider storage={storage}>
          <Probe />
        </ThemeProvider>,
      );
      expect(last.state).toMatchObject({ hue: "amber", hueChosen: false });
      act(() => {
        last.state?.setHue("rose");
      });
      await flush();
      expect(last.state).toMatchObject({ hue: "rose", hueChosen: true });
      expect(document.documentElement.dataset.hue).toBe("rose");
      expect(storage.kept.get("ngfxe.hue")).toBe("rose");
    } finally {
      style.remove();
      invalidateTokens();
    }
  });

  it("colours the browser's bars as the theme's background in the mode shown", async () => {
    const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
    const r = render(
      <ThemeProvider mode="dark" hue="blue" onMode={vi.fn()} onHue={vi.fn()} storage={storageOf()}>
        <Probe />
      </ThemeProvider>,
    );
    await flush();
    expect(meta?.content).toBe("#0e0e0e");
    r.rerender(
      <ThemeProvider mode="light" hue="blue" onMode={vi.fn()} onHue={vi.fn()} storage={storageOf()}>
        <Probe />
      </ThemeProvider>,
    );
    await flush();
    expect(meta?.content).toBe("#fcfcfc");
  });

  it("shows a development build's theme once its stylesheet arrives; a release build has none to choose", async () => {
    let arrive: () => void = () => undefined;
    const load = vi.fn(
      () =>
        new Promise<void>((ok) => {
          arrive = ok;
        }),
    );
    (globalThis as Record<string, unknown>)[REGISTRY_HOOK] = {
      themes: [
        { id: "default", name: "Monolith" },
        { id: "odd", name: "Odd" },
      ],
      load,
    };
    const storage = storageOf();
    render(
      <ThemeProvider storage={storage}>
        <Probe />
      </ThemeProvider>,
    );
    expect(last.state?.themes.map((t) => t.id)).toEqual(["default", "odd"]);
    act(() => {
      last.state?.setTheme("odd");
    });
    expect(load).toHaveBeenCalledWith("odd");
    expect(document.documentElement.dataset.uiTheme).toBeUndefined();
    await act(async () => {
      arrive();
      await Promise.resolve();
    });
    expect(document.documentElement.dataset.uiTheme).toBe("odd");
    expect(storage.kept.get("ngfxe.ui-theme")).toBe("odd");
    act(() => {
      last.state?.setTheme("default");
    });
    expect(document.documentElement.dataset.uiTheme).toBeUndefined();
  });

  it("shows the default where the theme kept is one this build has not (a theme since removed), leaving the word kept", async () => {
    const load = vi.fn(() => Promise.resolve());
    (globalThis as Record<string, unknown>)[REGISTRY_HOOK] = {
      themes: [
        { id: "default", name: "Monolith" },
        { id: "spare", name: "Spare" },
      ],
      load,
    };
    const storage = storageOf(new Map([["ngfxe.ui-theme", "vernier"]]));
    render(
      <ThemeProvider storage={storage}>
        <Probe />
      </ThemeProvider>,
    );
    await flush();
    expect(last.state?.theme).toBe("default");
    expect(load).not.toHaveBeenCalled();
    expect(document.documentElement.dataset.uiTheme).toBeUndefined();
    // nothing written over it without a choice; a choice is its only writer
    expect([...storage.kept]).toEqual([["ngfxe.ui-theme", "vernier"]]);
    act(() => {
      last.state?.setTheme("spare");
    });
    await flush();
    expect(load).toHaveBeenCalledWith("spare");
    expect(storage.kept.get("ngfxe.ui-theme")).toBe("spare");
  });

  it("says the default in a release build, whatever theme a development build kept", async () => {
    const storage = storageOf(new Map([["ngfxe.ui-theme", "spare"]]));
    render(
      <ThemeProvider storage={storage}>
        <Probe />
      </ThemeProvider>,
    );
    await flush();
    expect(last.state).toMatchObject({ theme: "default", themes: [] });
    expect(document.documentElement.dataset.uiTheme).toBeUndefined();
  });
});

describe("the theme's values read back", () => {
  it("are read once and read again when the mode changes", async () => {
    expect(readToken("--background")).toBe("oklch(0.99 0 0)");
    const changed = vi.fn();
    const off = onTokens(changed);
    document.documentElement.dataset.mode = "dark";
    await flush();
    expect(changed).toHaveBeenCalled();
    expect(readToken("--background")).toBe("oklch(0.165 0 0)");
    expect(readTokens(["--chrome-top-bar", "--dur-panel"])).toEqual({
      "--chrome-top-bar": "3rem",
      "--dur-panel": "200ms",
    });
    off();
  });

  it("give a duration in milliseconds and a plain length in pixels", () => {
    expect(tokenMs("--dur-panel")).toBe(200);
    expect(parseLength("3rem")).toBe(48);
    expect(parseLength("356px")).toBe(356);
    expect(parseLength("-2px")).toBe(-2);
    expect(parseLength("calc(1rem + 2px)")).toBeNaN();
  });
});
