// SPDX-License-Identifier: MPL-2.0
// The access link's page shows ngfxe's wordmark alone, no mark (the page's icon is the mark's place): a static page, so
// it carries a copy of the UI kit's path, held here to the kit's; the name said in text for a screen reader.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { COLUMNS, ROWS, WORDMARK_PATH } from "@ngfxe/brand/wordmark";

const page = readFileSync(join(import.meta.dirname, "..", "..", "pass", "index.html"), "utf8");

describe("the access link's page's wordmark", () => {
  it("is the kit's path, crisp, hidden from screen readers, the name beside it in text", () => {
    const svg = /<svg data-wordmark=""[^>]*>\s*<path\s+d="([^"]+)"\s*\/>\s*<\/svg>/.exec(page);
    expect(svg?.[1]).toBe(WORDMARK_PATH);
    const open = svg?.[0].split(">")[0] ?? "";
    expect(open).toContain(`viewBox="0 0 ${COLUMNS} ${ROWS}"`);
    expect(open).toContain('shape-rendering="crispEdges"');
    expect(open).toContain('aria-hidden="true"');
    expect(page).toMatch(/<h1>[\s\S]*<span class="sr-only">ngfxe<\/span>\s*<\/h1>/);
    // the wordmark alone: no mark beside it
    expect(/<h1>([\s\S]*?)<\/h1>/.exec(page)?.[1]?.match(/<svg /g)).toHaveLength(1);
    // 2-px cells, as in the app's top bar
    expect(page).toMatch(/h1 svg\[data-wordmark\] \{\s*width: 54px;\s*height: 16px;/);
  });
});
