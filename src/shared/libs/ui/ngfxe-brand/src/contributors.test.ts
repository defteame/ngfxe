// SPDX-License-Identifier: MPL-2.0
// The contributors the app credits (`./project.ts`'s `CONTRIBUTORS`) are the README's, word for word: each paragraph of
// its acknowledgements after their first and before their tables is a contributor's line, and the list holds those
// lines in that order, each line's pieces (`creditPieces`: its text and links) making its words again. The README read
// is the repository's, or the one `NGFXE_README` names (a branch's that carries a line the repository's does not yet).

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { CONTRIBUTORS, creditPieces, type CreditPiece } from "./project";

/** The README the list is held to. */
const README = process.env.NGFXE_README ?? join(import.meta.dirname, "../../../../../../README.md");

/** The contributors' lines of a README: its acknowledgements' paragraphs after the first, before the first table's
 *  heading, each its lines joined. */
function contributorLines(readme: string): string[] {
  const lines = readme.split(/\r?\n/);
  const start = lines.findIndex((l) => l.trim() === "## Acknowledgements");
  if (start < 0) return [];
  const end = lines.findIndex((l, i) => i > start && /^##?#? /.test(l));
  const body = lines.slice(start + 1, end < 0 ? undefined : end).join("\n");
  const paragraphs = body
    .split(/\n\s*\n/)
    .map((p) => p.trim().replace(/\s*\n\s*/g, " "))
    .filter((p) => p !== "");
  return paragraphs.slice(1);
}

/** A credit's pieces as Markdown: each link `[text](address)`, the rest as it is. */
function markdown(pieces: readonly CreditPiece[]): string {
  return pieces.map((p) => (p.href === undefined ? p.text : `[${p.text}](${p.href})`)).join("");
}

describe("the contributors", () => {
  it("are the README's, word for word and in its order", () => {
    expect(CONTRIBUTORS.map((c) => c.words)).toEqual(contributorLines(readFileSync(README, "utf8")));
  });

  it("each make their words again from their pieces, every link an https address", () => {
    for (const c of CONTRIBUTORS) {
      const pieces = creditPieces(c.words);
      expect(markdown(pieces)).toBe(c.words);
      for (const p of pieces) if (p.href !== undefined) expect(new URL(p.href).protocol).toBe("https:");
    }
    expect(creditPieces("A ([b](https://example.com/b)) c.")).toEqual([
      { text: "A (" },
      { text: "b", href: "https://example.com/b" },
      { text: ") c." },
    ]);
    expect(creditPieces("no link")).toEqual([{ text: "no link" }]);
  });

  it("are read from a README's acknowledgements alone: their first paragraph and their tables left out", () => {
    const readme = [
      "## Contributing",
      "",
      "Not this.",
      "",
      "## Acknowledgements",
      "",
      "The intro, over",
      "two lines.",
      "",
      "Phone A support was contributed by someone ([pull request #1](https://example.com/1)).",
      "",
      "Phone B support was contributed by another.",
      "",
      "### Code and data in ngfxe",
      "",
      "| Source | How it's used |",
      "",
      "## Licence",
    ].join("\n");
    expect(contributorLines(readme)).toEqual([
      "Phone A support was contributed by someone ([pull request #1](https://example.com/1)).",
      "Phone B support was contributed by another.",
    ]);
  });
});
