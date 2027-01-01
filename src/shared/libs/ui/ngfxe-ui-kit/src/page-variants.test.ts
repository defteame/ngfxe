// SPDX-License-Identifier: MPL-2.0
// The variants that ask how the page lies (`styles.css`: landscape, portrait, phone-upright, low, sm, md and their max-),
// as Tailwind compiles them: on an unturned page each is Tailwind's own and weighs the same; on a turned page the window's
// sides are swapped.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { compile } from "tailwindcss";
import { describe, expect, it } from "vitest";

const sheet = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");

/** The sheet's block that starts with `head`, to the brace that closes it. */
function block(head: string): string {
  const from = sheet.indexOf(`${head} {`);
  const to = sheet.indexOf("\n}\n", from);
  if (from < 0 || to < 0) throw new Error(`no ${head} in styles.css`);
  return sheet.slice(from, to + 2);
}

const NAMES = ["landscape", "portrait", "phone-upright", "sm", "max-sm", "md", "max-md"];
const THEME = "@theme { --breakpoint-sm: 40rem; --breakpoint-md: 48rem; }\n@tailwind utilities;\n";

const TURNED = ":root[data-turned] *";
const UNTURNED = ":root:not([data-turned]) *";

/** What `NAME:flex` compiles to with the sheet's own `variants`: each rule's media query ("" where it has none) and its
 *  condition on the page ("" where it has none). */
async function rules(name: string, variants = ""): Promise<{ media: string; page: string }[]> {
  const css = (await compile(THEME + variants)).build([`${name}:flex`]).replace(/\s+/g, " ");
  const found = [
    ...css.matchAll(/(?:@media ([^{]+?) \{ )?\.[a-z-]+\\:flex(\S*?|:where\([^{]*\)) \{ display: flex; \}/g),
  ];
  return found.map(([, media = "", more = ""]) => ({ media, page: /^:where\((.*)\)$/.exec(more)?.[1] ?? more }));
}

describe("the variants by the page", () => {
  const own = NAMES.map((n) => block(`@custom-variant ${n}`)).join("\n");
  const under = async (name: string, page: string) => (await rules(name, own)).filter((r) => r.page === page);

  it("are Tailwind's own on an unturned page", async () => {
    for (const name of NAMES.filter((n) => n !== "phone-upright")) {
      const unturned = (await rules(name, own)).filter((r) => r.page !== TURNED);
      expect(unturned.map((r) => r.media)).toEqual((await rules(name)).map((r) => r.media));
      expect(unturned).toHaveLength(1);
    }
  });

  it("read a turned page's width off the window's height", async () => {
    expect(await under("sm", TURNED)).toEqual([{ media: "(height >= 40rem)", page: TURNED }]);
    expect(await under("max-sm", TURNED)).toEqual([{ media: "(height < 40rem)", page: TURNED }]);
    expect(await under("md", TURNED)).toEqual([{ media: "(height >= 48rem)", page: TURNED }]);
    expect(await under("max-md", TURNED)).toEqual([{ media: "(height < 48rem)", page: TURNED }]);
  });

  it("take a turned page for one on its side in any window, never for an upright one", async () => {
    expect(await under("landscape", TURNED)).toEqual([{ media: "", page: TURNED }]);
    for (const name of ["portrait", "phone-upright"])
      expect((await rules(name, own)).map((r) => r.page)).toEqual([UNTURNED]);
  });

  it("take a window for a low one by its height, never where the page is turned in it", async () => {
    expect(await rules("low", block("@custom-variant low"))).toEqual([
      { media: "(max-height: 299.98px)", page: UNTURNED },
    ]);
  });

  it("weigh what Tailwind's weigh: a condition on the page stands in a :where() alone", async () => {
    for (const name of NAMES) for (const r of await rules(name, own)) expect(["", TURNED, UNTURNED]).toContain(r.page);
  });
});
