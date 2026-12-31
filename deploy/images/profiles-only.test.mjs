// SPDX-License-Identifier: MPL-2.0
//
// The guard of an images run for profiles alone (`node --test deploy/images/profiles-only.test.mjs`;
// `cargo xtask deploy check` runs it): what `ngfxe factory publish --dry-run` says would be written goes through only
// where that is the profiles asked for.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { main, problems } from "./profiles-only.mjs";

const BUILDS = ["ab12-v4.55.01", "cd34-v02300"];
const PROFILE = "would write the stamp, the translator's profile";

/** A dry run's lines: its head, `rows` and its last line. */
const said = (...rows) =>
  [
    "from      https://store.example/ci/staging/1-1",
    "to        https://store.example/files  (index https://store.example/ci/index)  (a dry run: nothing is written)",
    ...rows,
    "publish (a dry run): 2 would be written, 0 the same, 0 failed in 9.1 s; files in https://store.example/files, the index in https://store.example/ci/index",
    "",
  ].join("\n");
const row = (build, note, word = "WOULD PUT") =>
  `  ${word} ${build}-r3-m41  Nokia 0000 (AB-12) V 4.55.01, r3-m41  136.0 MiB -> 29.8 MiB  (${note})`;
const good = [row(BUILDS[0], PROFILE), row(BUILDS[1], "would write the translator's profile")];

test("the profiles asked for go through, with their making's stamp, or with nothing new", () => {
  assert.deepEqual(problems(said(...good), BUILDS), []);
  assert.deepEqual(problems(said(...good).replaceAll("\n", "\r\n"), BUILDS), []);
  const same = row(BUILDS[1], "the store has these files", "SAME     ");
  assert.deepEqual(problems(said(good[0], same), BUILDS), []);
  assert.deepEqual(problems(said(good[0], row(BUILDS[1], "would write the stamp")), BUILDS), []);
});

test("anything else stops it", () => {
  for (const [why, rows, told] of [
    [
      "an image's member",
      [row(BUILDS[0], `would write the member, the stamp, the translator's profile`), good[1]],
      /more/,
    ],
    ["another medium", [row(BUILDS[0], `would write ape.nand, the translator's profile`), good[1]], /more/],
    ["an index entry", [row(BUILDS[0], `would write the index entry, the translator's profile`), good[1]], /more/],
    ["an image nobody asked for", [...good, row("ef56-0100", PROFILE)], /nobody asked/],
    ["a build without a row", [good[0]], /cd34-v02300: 0 rows/],
    ["a build's row twice", [...good, good[1]], /cd34-v02300: 2 rows/],
    [
      "another die under the same id",
      [good[0], `  FAIL      ${BUILDS[1]}-r3-m41 the index names another die -- an image id is one die`],
      /not a row/,
    ],
    [
      "a profile left out",
      [
        good[0],
        row(BUILDS[1], "the store has these files", "SAME     "),
        "            without its translator's profile: it shares bytes",
      ],
      /not a row.*without its/,
    ],
    ["a run that writes", [good[0], row(BUILDS[1], "wrote the translator's profile", "PUBLISHED")], /not a row/],
  ]) {
    const bad = problems(said(...rows), BUILDS);
    assert.ok(bad.length > 0 && told.test(bad.join("\n")), `${why}: ${JSON.stringify(bad)}`);
  }
  assert.equal(problems("", BUILDS).length, 2, "a run that said nothing");
});

test("its exit code: 0 to go on, 1 to stop, 2 without builds", () => {
  const run = (args, input) =>
    spawnSync(process.execPath, [fileURLToPath(new URL("./profiles-only.mjs", import.meta.url)), ...args], {
      input,
      encoding: "utf8",
    });
  const ok = run(["--builds", BUILDS.join(" ")], said(...good));
  assert.equal(ok.status, 0, ok.stderr);
  assert.match(ok.stdout, /nothing but the profiles of ab12-v4\.55\.01 and cd34-v02300/);
  assert.equal(run(["--builds", BUILDS.join(" ")], said(good[0])).status, 1);
  assert.equal(run(["--builds", " "], said(...good)).status, 2);
  assert.equal(
    main([], "", () => {}),
    2,
  );
});
