// SPDX-License-Identifier: MPL-2.0
// Tests of `./editor-review.mjs`: which shots are the editor's (its matrix states, a scene's screens); a review kept
// across runs, a new shot coming in unreviewed; what fails `--check`: an unreviewed shot, a review finding, a
// detector's blocking finding, but not a detector's note.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { blockers, editorShots, isEditorShot, merged } from "./editor-review.mjs";

test("the editor's shots: its matrix states and its scenes' screens, no other screen's", () => {
  assert.ok(isEditorShot({ state: "skin-editor-pen-mid", screen: "skinEditing" }));
  assert.ok(isEditorShot({ scene: "skin-editor-radius", label: "radius-mid-drag" }));
  assert.ok(!isEditorShot({ state: "skins-long-editor", screen: "skins" }));
  assert.ok(!isEditorShot({ state: "home" }));
  const dir = mkdtempSync(join(tmpdir(), "editor-review-"));
  try {
    mkdirSync(join(dir, "dark", "skin-editor-radius"), { recursive: true });
    writeFileSync(join(dir, "home__1440__mouse__dark.png"), "");
    writeFileSync(join(dir, "home__1440__mouse__dark.json"), JSON.stringify({ state: "home" }));
    writeFileSync(join(dir, "skin-editor-pen-mid__1440__mouse__dark.png"), "");
    writeFileSync(
      join(dir, "skin-editor-pen-mid__1440__mouse__dark.json"),
      JSON.stringify({ state: "skin-editor-pen-mid" }),
    );
    writeFileSync(join(dir, "dark", "skin-editor-radius", "01-radius-mid-drag.png"), "");
    writeFileSync(
      join(dir, "dark", "skin-editor-radius", "01-radius-mid-drag.json"),
      JSON.stringify({ scene: "skin-editor-radius" }),
    );
    assert.deepEqual(
      editorShots(dir).map((s) => s.name),
      ["dark/skin-editor-radius/01-radius-mid-drag", "skin-editor-pen-mid__1440__mouse__dark"],
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a review kept across runs: a known shot keeps its verdict, a new one comes in unlooked, a gone one goes", () => {
  const kept = { shots: { a: { verdict: "pass", findings: [] }, gone: { verdict: "pass", findings: [] } } };
  const r = merged(kept, [{ name: "a" }, { name: "b" }]);
  assert.deepEqual(Object.keys(r.shots), ["a", "b"]);
  assert.equal(r.shots.a.verdict, "pass");
  assert.equal(r.shots.b.verdict, null);
});

test("what blocks the landing: unlooked shots, review findings, blocking detector findings; not a note", () => {
  const shots = [
    { name: "a", meta: { checks: [{ rule: "spacing", el: "div", detail: "a gap of 7 px" }] } },
    { name: "b", meta: { checks: [{ rule: "mark-contrast", el: "point:2 of key:0", detail: "1.40:1" }] } },
    { name: "c", meta: {} },
    { name: "d", meta: {} },
  ];
  const review = {
    shots: {
      a: { verdict: "pass", findings: [] },
      b: { verdict: "pass", findings: [] },
      c: { verdict: "findings", findings: [{ item: 6, box: [0, 0, 10, 10], words: "the hint cut to one line" }] },
      d: { verdict: null, findings: [] },
    },
  };
  assert.deepEqual(blockers(review, shots), [
    "b: mark-contrast: point:2 of key:0: 1.40:1",
    "c: item 6: the hint cut to one line",
    "d: not looked at",
  ]);
});
