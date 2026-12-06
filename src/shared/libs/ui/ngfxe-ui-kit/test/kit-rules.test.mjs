// SPDX-License-Identifier: MPL-2.0
// The kit rules' restyle check (../lint/kit-rules.mjs) on a page of one file: a kit element's own look restyled behind
// any variant is found, its layout is not.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { kitFindings } from "../lint/kit-rules.mjs";

/** The restyle findings of one page file. */
function restyled(body) {
  const root = mkdtempSync(join(tmpdir(), "kit-rules-"));
  try {
    writeFileSync(
      join(root, "Page.tsx"),
      `import { Button } from "@ngfxe/ui-kit/components/button";\nexport const Page = () => ${body};\n`,
    );
    return kitFindings(root).restyle.map((f) => f.what);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("a kit element's look restyled behind any variant is found", () => {
  assert.deepEqual(restyled(`<Button className="border-input">Go</Button>`), ["<Button> border-input"]);
  assert.deepEqual(restyled(`<Button className="hover:bg-card">Go</Button>`), ["<Button> hover:bg-card"]);
  assert.deepEqual(restyled(`<Button className="@lg:py-2">Go</Button>`), ["<Button> @lg:py-2"]);
  assert.deepEqual(restyled(`<Button className="[&_svg]:rounded-lg">Go</Button>`), ["<Button> [&_svg]:rounded-lg"]);
  assert.deepEqual(restyled(`<Button className="has-[>svg]:px-1">Go</Button>`), ["<Button> has-[>svg]:px-1"]);
});

test("its layout stays the page's", () => {
  assert.deepEqual(restyled(`<Button className="w-full @lg:w-fit self-start text-left">Go</Button>`), []);
});
