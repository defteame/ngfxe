// SPDX-License-Identifier: MPL-2.0
// The public sources: the ids a statement cites, read by the catalog tool's rule, and `sources.yaml` as the page reads
// it.
import { describe, expect, it } from "vitest";

import { citedSources, sourcesOf } from "./sources.ts";

describe("the public sources", () => {
  it("the ids a text cites: not inside a word, a path or a web address", () => {
    expect(citedSources("census:dct4 core; doc:rh30/L3 L4 Issue 2 2004-11 RH-30 RH-31/02-rh30-parts p. 11")).toEqual([
      "census:dct4",
      "doc:rh30",
    ]);
    expect(citedSources("(prior:manifest row 129); survey:dossiers")).toEqual(["prior:manifest", "survey:dossiers"]);
    // an unknown prefix is not a citation
    expect(citedSources("scope:radio design:architecture")).toEqual([]);
    expect(
      citedSources("https://example.org/doc:rh30 a/doc:rh30 xdoc:rh30 nokia-2003-03-11 the catalog: RH-18"),
    ).toEqual([]);
  });

  it("sources.yaml read as the page shows it, a key left out as null", () => {
    const read = sourcesOf({
      schema: 7,
      kinds: [{ kind: "measurement", description: "m" }],
      sources: [
        { id: "census:dct4", kind: "measurement", title: "t", date: "2026-10-08" },
        { id: "doc:rh30", kind: "service-documents", title: "d", publisher: "Nokia", designators: ["RH-30", "RH-31"] },
      ],
    });
    expect(read.kinds).toEqual([{ kind: "measurement", description: "m" }]);
    expect(read.sources.map((s) => [s.id, s.date, s.publisher, s.designators])).toEqual([
      ["census:dct4", "2026-10-08", null, []],
      ["doc:rh30", null, "Nokia", ["RH-30", "RH-31"]],
    ]);
    expect(sourcesOf(null)).toEqual({ kinds: [], sources: [] });
  });
});
