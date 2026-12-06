// SPDX-License-Identifier: MPL-2.0
//
// The bump's commit against a scratch pair of repositories (`node --test deploy/bump`; `cargo xtask deploy check`
// runs it): a bump committed and pushed; main moved meanwhile (exit 3, nothing pushed); a patch outside a bump's paths,
// moving another submodule, or not moving its own to the commit asked, refused.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { main, refusal } from "./commit.mjs";

const A = "a".repeat(40);
const B = "b".repeat(40);
const C = "c".repeat(40);

function git(cwd, ...args) {
  return execFileSync(
    "git",
    ["-c", "user.name=t", "-c", "user.email=t@t.invalid", "-c", "commit.gpgsign=false", ...args],
    {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    },
  ).trim();
}

/** An origin with ngfxe's gitlink and another one, and a generated page; a clone of it; the bump's patch made in a second clone. */
function scratch(change) {
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-bump-"));
  const origin = join(dir, "origin.git");
  git(dir, "init", "-q", "--bare", "-b", "main", origin);
  const seed = join(dir, "seed");
  git(dir, "clone", "-q", origin, seed);
  mkdirSync(join(seed, "data"), { recursive: true });
  writeFileSync(join(seed, "data", "generated.md"), "old\n");
  git(seed, "add", "data/generated.md");
  git(seed, "update-index", "--add", "--cacheinfo", `160000,${A},modules/ngfxe-assets`);
  git(seed, "update-index", "--add", "--cacheinfo", `160000,${A},modules/ngfxe-other`);
  git(seed, "commit", "-q", "-m", "seed");
  git(seed, "push", "-q", "origin", "HEAD:main");
  // the regen's side: the patch
  const regen = join(dir, "regen");
  git(dir, "clone", "-q", origin, regen);
  change(regen);
  const patch = join(dir, "bump.patch");
  writeFileSync(patch, execFileSync("git", ["diff", "--cached", "--binary"], { cwd: regen }));
  // the commit job's side: main checked out
  const work = join(dir, "work");
  git(dir, "clone", "-q", origin, work);
  return { dir, origin, seed, work, patch };
}

const bumped = (r) => {
  git(r, "update-index", "--cacheinfo", `160000,${B},modules/ngfxe-assets`);
  writeFileSync(join(r, "data", "generated.md"), "new\n");
  git(r, "add", "data/generated.md");
};

test("a bump: the gitlink and the generated page, one commit by the bot, pushed", () => {
  const s = scratch(bumped);
  try {
    const [code, line] = main(["--satellite", "ngfxe-assets", "--commit", B, "--patch", s.patch], s.work);
    assert.equal(code, 0, line);
    assert.match(line, /^bump: modules: ngfxe-assets at bbbbbbbbbbbb -- committed to main/);
    const log = git(s.origin, "log", "-1", "--format=%an|%s", "main");
    assert.equal(log, "github-actions[bot]|modules: ngfxe-assets at bbbbbbbbbbbb");
    assert.equal(git(s.origin, "rev-parse", "main:modules/ngfxe-assets"), B);
    assert.equal(git(s.origin, "rev-parse", "main:modules/ngfxe-other"), A);
  } finally {
    rmSync(s.dir, { recursive: true, force: true });
  }
});

test("main moved meanwhile: exit 3, nothing pushed", () => {
  const s = scratch(bumped);
  try {
    writeFileSync(join(s.seed, "other.txt"), "x\n");
    git(s.seed, "add", "other.txt");
    git(s.seed, "commit", "-q", "-m", "elsewhere");
    git(s.seed, "push", "-q", "origin", "HEAD:main");
    const before = git(s.origin, "rev-parse", "main");
    const [code] = main(["--satellite", "ngfxe-assets", "--commit", B, "--patch", s.patch], s.work);
    assert.equal(code, 3);
    assert.equal(git(s.origin, "rev-parse", "main"), before);
  } finally {
    rmSync(s.dir, { recursive: true, force: true });
  }
});

test("main moved since the regeneration ran (--base): exit 3, nothing committed", () => {
  const s = scratch(bumped);
  try {
    const before = git(s.origin, "rev-parse", "main");
    const [code, line] = main(
      ["--satellite", "ngfxe-assets", "--commit", B, "--patch", s.patch, "--base", "d".repeat(40)],
      s.work,
    );
    assert.equal(code, 3, line);
    assert.equal(git(s.origin, "rev-parse", "main"), before);
    const [ok] = main(["--satellite", "ngfxe-assets", "--commit", B, "--patch", s.patch, "--base", before], s.work);
    assert.equal(ok, 0, "on the very main it ran on");
  } finally {
    rmSync(s.dir, { recursive: true, force: true });
  }
});

test("refused: a workflow touched, another submodule moved, the gitlink not at the commit asked", () => {
  const cases = [
    [
      (r) => {
        bumped(r);
        mkdirSync(join(r, ".github", "workflows"), { recursive: true });
        writeFileSync(join(r, ".github", "workflows", "x.yml"), "x\n");
        git(r, "add", ".github/workflows/x.yml");
      },
      B,
      /\.github\/workflows\/x\.yml: a bump changes no workflow/,
    ],
    [
      (r) => {
        bumped(r);
        git(r, "update-index", "--cacheinfo", `160000,${C},modules/ngfxe-other`);
      },
      B,
      /another submodule/,
    ],
    [bumped, C, /would not stand at cccccccccccc/],
  ];
  for (const [change, commit, why] of cases) {
    const s = scratch(change);
    try {
      const before = git(s.origin, "rev-parse", "main");
      const [code, line] = main(["--satellite", "ngfxe-assets", "--commit", commit, "--patch", s.patch], s.work);
      assert.equal(code, 1, line);
      assert.match(line, why);
      assert.equal(git(s.origin, "rev-parse", "main"), before, "nothing pushed");
    } finally {
      rmSync(s.dir, { recursive: true, force: true });
    }
  }
});

test("its refusals as data", () => {
  assert.equal(refusal("ngfxe-assets", A, ["modules/ngfxe-assets", "docs/x.md"]), null);
  assert.match(refusal("ngfxe-other", A, ["modules/ngfxe-other"]), /no submodule/);
  assert.match(refusal("ngfxe-assets", "abc", ["modules/ngfxe-assets"]), /no full commit id/);
  assert.match(refusal("ngfxe-assets", A, ["docs/x.md"]), /does not move/);
  assert.match(refusal("ngfxe-assets", A, ["modules/ngfxe-assets", "deploy/x"]), /no workflow, hook or deployment/);
  assert.match(refusal("ngfxe-assets", A, ["modules/ngfxe-assets", "../x"]), /outside the tree/);
});
