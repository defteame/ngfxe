// SPDX-License-Identifier: MPL-2.0
// The shot matrix's states (`./matrix.mjs`): each run reports a state whose way is lost or which is absent by design,
// and any other failure as not reached. What a state changes in the page is undone however it ends, so a lost state
// leaves nothing behind for the states after it.

/** A state's way gone (a control moved or renamed), or a page that never settles for its shot: reported among the run's
 *  failures (exit code 1), never quietly as not reached. */
export class Lost extends Error {}

/** A state the page has only in a build of another shape (`d.absent`): reported as absent, neither not reached nor a
 *  failure. */
export class Absent extends Error {}

/** One window's states. `at` is the window's part of a shot's name (`__<size>__<pointer>__<mode>`); `lost`, `absent`
 *  and `skipped` are the run's lists; `escape` runs first after a failed state (it closes an open menu or dialog).
 *  `state(name, f)` runs a state's steps and its shot. `undo(f)` registers a clean-up as a state changes the page; the
 *  clean-ups run when the state ends, however it ends, latest first, after `escape`. A failing clean-up is reported
 *  among the failures, since the states after it may see what it should have undone. */
export function stateRunner({ at, lost, absent, skipped, escape }) {
  /** The running state's clean-ups (null between states). */
  let undos = null;
  const said = (e) => String(e?.message ?? e).split("\n")[0];
  return {
    undo(f) {
      if (undos === null) throw new Error("a clean-up kept outside a state");
      undos.push(f);
    },
    async state(name, f) {
      undos = [];
      try {
        await f();
      } catch (e) {
        if (e instanceof Lost) lost.push(`${name}${at}: ${said(e)}`);
        else if (e instanceof Absent) absent.push(`${name}${at}: ${said(e)}`);
        else skipped.push(`${name}${at}: ${said(e)}`);
        await escape().catch(() => {});
      } finally {
        const todo = undos.reverse();
        undos = null;
        for (const u of todo) {
          try {
            await u();
          } catch (e) {
            lost.push(`${name}${at}: its clean-up failed, what it changed may be in the states after it: ${said(e)}`);
          }
        }
      }
    },
  };
}
