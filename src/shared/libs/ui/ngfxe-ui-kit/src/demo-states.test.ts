// SPDX-License-Identifier: MPL-2.0
// The gallery's still states (`./styles.css`'s `demo-hover` and `demo-focus` variants): a class under either applies
// on the element that carries the state's `data-demo-state`, and nowhere else.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

import { compile } from "tailwindcss";
import { describe, expect, it } from "vitest";

const require = createRequire(import.meta.url);
const utilities = require.resolve("tailwindcss/utilities.css");

describe("the gallery's still states", () => {
  it("apply a class on the element that says its state", async () => {
    const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
    const variants = sheet.split("\n").filter((l) => l.startsWith("@custom-variant demo-"));
    expect(variants).toHaveLength(2);
    const c = await compile(`@import "tailwindcss/utilities";\n${variants.join("\n")}`, {
      base: ".",
      loadStylesheet: (_id: string, base: string) =>
        Promise.resolve({ path: utilities, base, content: readFileSync(utilities, "utf8") }),
    });
    const css = c.build(["demo-hover:underline", "demo-focus:italic"]);
    expect(css).toMatch(/\.demo-hover\\:underline\[data-demo-state="hover"\] \{\s*text-decoration-line: underline;/);
    expect(css).toMatch(/\.demo-focus\\:italic\[data-demo-state="focus-visible"\] \{\s*font-style: italic;/);
  });
});
