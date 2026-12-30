// SPDX-License-Identifier: MPL-2.0
// Tests of `./matrix-state.mjs` over a fake page with a diagnostics mark it can show and a sound that can be held at a
// shot, run as the matrix runs a window's states: what a state changes is undone however it ends (shot, lost at its
// shot, absent, not reached), latest first, after a failed state's escape; the next state is shot as the page was
// before; a failing clean-up is reported among the run's failures.
import assert from "node:assert/strict";
import { test } from "node:test";

import { Absent, Lost, stateRunner } from "./matrix-state.mjs";

/** A fake page with a diagnostics mark (`diag`), a toggled bar (`bar`) and a sound that holds at the shots `heldAt`
 *  names. It records its shots (the page as each was shot), its escapes and the run's lists. */
function piece({ heldAt = [] } = {}) {
  const page = { diag: false, bar: "shown" };
  const shots = [];
  const escapes = [];
  const lists = { lost: [], absent: [], skipped: [] };
  const run = stateRunner({
    at: "__1024__finger__light",
    ...lists,
    escape: async () => {
      escapes.push({ ...page });
    },
  });
  /** The matrix's shot: refused while the sound holds (`Lost`, as the matrix's), else the page recorded as shot. */
  const shot = async (name) => {
    if (heldAt.includes(name)) throw new Lost("the page's sound held at the shot: the note: Tap anywhere for sound");
    shots.push({ name, ...page });
  };
  /** The diagnostics mark put on the page, and what takes it off (`diagMark`'s). */
  const diagMark = async () => {
    page.diag = true;
    return async () => {
      page.diag = false;
    };
  };
  return { page, shots, escapes, ...lists, run, shot, diagMark };
}

test("a state lost at its shot still undoes what it changed: the state after it is shot without it", async () => {
  const p = piece({ heldAt: ["phone-diag"] });
  await p.run.state("phone-diag", async () => {
    p.run.undo(await p.diagMark());
    await p.shot("phone-diag");
  });
  await p.run.state("phone-palette", () => p.shot("phone-palette"));
  assert.deepEqual(p.lost, [
    "phone-diag__1024__finger__light: the page's sound held at the shot: the note: Tap anywhere for sound",
  ]);
  assert.deepEqual(
    p.shots.map((s) => [s.name, s.diag]),
    [["phone-palette", false]],
    "the next shot without the diagnostics mark",
  );
});

test("a state shot as it should be undoes what it changed after its shot, its shot with the change", async () => {
  const p = piece();
  await p.run.state("phone-diag", async () => {
    p.run.undo(await p.diagMark());
    await p.shot("phone-diag");
  });
  await p.run.state("phone", () => p.shot("phone"));
  assert.deepEqual(
    p.shots.map((s) => [s.name, s.diag]),
    [
      ["phone-diag", true],
      ["phone", false],
    ],
  );
  assert.deepEqual([p.lost, p.absent, p.skipped], [[], [], []]);
});

test("a state not reached, or absent by design, undoes what it changed too, the latest change first, after its escape", async () => {
  const p = piece();
  const order = [];
  await p.run.state("phone-bar-collapsed", async () => {
    p.page.bar = "hidden";
    p.run.undo(async () => {
      order.push(`bar back, the mark ${String(p.page.diag)}`);
      p.page.bar = "shown";
    });
    p.run.undo(async () => {
      order.push("mark off");
      p.page.diag = false;
    });
    p.page.diag = true;
    throw new Error("nothing to press: Show bar");
  });
  await p.run.state("home-diag", async () => {
    p.run.undo(await p.diagMark());
    throw new Absent("the collector's mark module: the development server's alone, not a build's");
  });
  await p.run.state("phone", () => p.shot("phone"));
  assert.deepEqual(order, ["mark off", "bar back, the mark false"]);
  assert.deepEqual(p.escapes[0], { diag: true, bar: "hidden" }, "the escape first, the changes still there");
  assert.equal(p.skipped.length, 1);
  assert.equal(p.absent.length, 1);
  assert.deepEqual(p.shots, [{ name: "phone", diag: false, bar: "shown" }]);
});

test("a clean-up that fails is said among the run's failures, and the next clean-up still runs", async () => {
  const p = piece();
  await p.run.state("phone-menu-collapsed", async () => {
    p.run.undo(async () => {
      p.page.diag = false;
    });
    p.run.undo(async () => {
      throw new Error("nothing to press: [data-menu-toggle]");
    });
    p.page.diag = true;
    await p.shot("phone-menu-collapsed");
  });
  assert.deepEqual(p.lost, [
    "phone-menu-collapsed__1024__finger__light: its clean-up failed, what it changed may be in the states after it: nothing to press: [data-menu-toggle]",
  ]);
  assert.equal(p.page.diag, false);
});
