// SPDX-License-Identifier: MPL-2.0
// The desktop program's own updates as the page keeps them (../src/update.ts): none in a browser; in a shell the state
// it tells read and checked, each change told to the page's listeners, an ask's state after it, a refusal's words.

import { expect, test } from "vitest";

import { createUpdates, parseStatus, type UpdateAsk, type UpdateIpc } from "../src/update.ts";

const idle = {
  current: "0.1.2",
  check: true,
  dismissed: null,
  updated: null,
  failed: null,
  phase: { state: "idle" },
};
const available = {
  ...idle,
  phase: {
    state: "available",
    version: "0.1.3",
    page: "https://github.com/defteame/ngfxe/releases/tag/v0.1.3",
    size: 9,
    manual: null,
  },
};

/** A shell: its watcher kept, its asks noted and answered by `answer`. */
function shell(answer: (a: UpdateAsk) => unknown = () => idle): {
  ipc: UpdateIpc;
  tell: (v: unknown) => void;
  asked: UpdateAsk[];
} {
  let watcher: ((v: unknown) => void) | null = null;
  const asked: UpdateAsk[] = [];
  return {
    ipc: {
      watch: (tell) => {
        watcher = tell;
        return Promise.resolve(idle);
      },
      ask: (a) => {
        asked.push(a);
        return Promise.resolve(answer(a));
      },
    },
    tell: (v) => watcher?.(v),
    asked,
  };
}

const tick = () => new Promise<void>((ok) => setTimeout(ok, 0));

test("a browser has no update of its own", () => {
  expect(createUpdates()).toBeNull();
});

test("the state the shell tells is read and checked", () => {
  expect(parseStatus(idle)).toEqual(idle);
  expect(parseStatus(available)?.phase).toEqual(available.phase);
  // an older shell without `failed`, or with a field this page does not read (`privacy`): read all the same
  expect(parseStatus({ ...idle, failed: undefined })?.failed).toBeNull();
  expect(parseStatus({ ...idle, privacy: false })).toEqual(idle);
  for (const bad of [
    null,
    "idle",
    { ...idle, check: "yes" },
    { ...idle, phase: { state: "exploded" } },
    { ...idle, phase: { state: "ready" } },
    { ...idle, current: 3 },
  ]) {
    expect(parseStatus(bad)).toBeNull();
  }
});

test("each change the shell tells reaches the page's listeners", async () => {
  const s = shell();
  const u = createUpdates(s.ipc);
  expect(u).not.toBeNull();
  if (u === null) return;
  expect(u.get()).toBeNull();
  let heard = 0;
  const off = u.subscribe(() => {
    heard++;
  });
  await tick();
  expect(u.get()?.phase.state).toBe("idle");
  s.tell(available);
  expect(u.get()?.phase).toEqual(available.phase);
  s.tell({ nonsense: true });
  expect(u.get()?.phase.state).toBe("available");
  expect(heard).toBe(2);
  off();
  s.tell(idle);
  expect(heard).toBe(2);
});

test("an ask takes the state the shell answers, and a refusal comes back in words", async () => {
  const s = shell((a) => {
    if (a.do === "restart") throw new Error("C:\\ngfxe\\README.txt could not be renamed: in use");
    return { ...available, dismissed: a.do === "dismiss" ? a.version : null };
  });
  const u = createUpdates(s.ipc);
  if (u === null) throw new Error("no store");
  expect(await u.ask({ do: "dismiss", version: "0.1.3" })).toBeNull();
  expect(u.get()?.dismissed).toBe("0.1.3");
  expect(await u.ask({ do: "restart" })).toBe("C:\\ngfxe\\README.txt could not be renamed: in use");
  expect(s.asked).toEqual([{ do: "dismiss", version: "0.1.3" }, { do: "restart" }]);
});
