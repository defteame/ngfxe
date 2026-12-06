// SPDX-License-Identifier: MPL-2.0
// The colour mode set before the first frame (`public/appearance.js`): the mode this browser keeps, under the kit's key
// or its older one, as the module reads it; an unknown mode, or no storage, leaves the page's default.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { runInNewContext } from "node:vm";

import { afterEach, describe, expect, it } from "vitest";

import { LEGACY_MODE_KEY, MODE_KEY, MODES } from "@ngfxe/ui-kit/theme";

const APP = join(import.meta.dirname, "../..");
const script = readFileSync(join(APP, "public/appearance.js"), "utf8");

const page = readFileSync(join(APP, "index.html"), "utf8");

/** The page's `<meta name="color-scheme">` as `index.html` has it, on the test's document. */
function schemeMeta(): HTMLMetaElement {
  document.head.innerHTML = '<meta name="color-scheme" content="dark" />';
  const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
  if (meta === null) throw new Error("no colour-scheme meta");
  return meta;
}

function run(kept: Record<string, string>): string | undefined {
  localStorage.clear();
  for (const [k, v] of Object.entries(kept)) localStorage.setItem(k, v);
  delete document.documentElement.dataset.mode;
  runInNewContext(script, { window: { localStorage }, document });
  return document.documentElement.dataset.mode;
}

afterEach(() => {
  localStorage.clear();
  delete document.documentElement.dataset.mode;
  document.head.innerHTML = "";
});

describe("the colour mode before the first frame", () => {
  it("is the mode kept, under the kit's key, else its older one", () => {
    for (const mode of MODES) expect(run({ [MODE_KEY]: mode })).toBe(mode);
    expect(run({ [LEGACY_MODE_KEY]: "light" })).toBe("light");
    expect(run({ [MODE_KEY]: "dark", [LEGACY_MODE_KEY]: "light" })).toBe("dark");
  });

  it("leaves the page's default for a mode it does not know, or none kept", () => {
    expect(run({ [MODE_KEY]: "sepia" })).toBeUndefined();
    expect(run({})).toBeUndefined();
  });

  it("is dark where none is kept, whatever the system's: the page's mode and its colour scheme say dark alone", () => {
    expect(page).toMatch(/<html lang="en" data-mode="dark">/);
    expect(page).toContain('<meta name="color-scheme" content="dark" />');
    expect(page).not.toMatch(/prefers-color-scheme/);
    const meta = schemeMeta();
    expect(run({})).toBeUndefined();
    expect(meta.content).toBe("dark");
    expect(run({ [MODE_KEY]: "sepia" })).toBeUndefined();
    expect(meta.content).toBe("dark");
  });

  it("gives the page's colour scheme the mode chosen: light, the system's, or dark", () => {
    const meta = schemeMeta();
    const want = { dark: "dark", light: "light", system: "light dark" } as const;
    for (const mode of MODES) {
      expect(run({ [MODE_KEY]: mode })).toBe(mode);
      expect(meta.content).toBe(want[mode]);
    }
    expect(run({ [LEGACY_MODE_KEY]: "system" })).toBe("system");
    expect(meta.content).toBe("light dark");
  });

  it("names the modes and keys the kit keeps, and runs before the page's module", () => {
    expect(script).toContain(JSON.stringify(MODE_KEY));
    expect(script).toContain(JSON.stringify(LEGACY_MODE_KEY));
    expect(script).toContain(JSON.stringify([...MODES]).replaceAll(",", ", "));
    const boot = page.indexOf('<script src="/appearance.js"></script>');
    expect(boot).toBeGreaterThan(0);
    expect(boot).toBeLessThan(page.indexOf('<script type="module"'));
  });
});
