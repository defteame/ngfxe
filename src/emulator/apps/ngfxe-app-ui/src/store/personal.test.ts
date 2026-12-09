// SPDX-License-Identifier: MPL-2.0
// The slice of the running phone's personal data: what it keeps of a read, and that it keeps nothing of a phone that went
// back in time.

import { expect, it, vi } from "vitest";
import { createStore } from "zustand/vanilla";

import type { Core, CoreEvents, PersonalData, PhoneStatus } from "../core/types";
import { personalSlice } from "./personal";
import type { AppState } from "./state";

function made(read: Core["readPersonal"]) {
  const heard = new Map<string, (payload: never) => void>();
  const core = {
    on: (event: string, f: (payload: never) => void) => {
      heard.set(event, f);
      return () => undefined;
    },
    ...(read === undefined ? {} : { readPersonal: read }),
  } as unknown as Core;
  const store = createStore<AppState>((set, get) => personalSlice(core, set, get) as AppState);
  const say = <E extends keyof CoreEvents>(event: E, payload: CoreEvents[E]) => {
    heard.get(event)?.(payload as never);
  };
  return { store, say };
}

const found = { contacts: [], messages: null, calendar: null, calls: null };
const status = (guest_ms: number) => ({ guest_ms }) as PhoneStatus;

it("keeps how a read goes, its pace and what it found, until the phone's own clock goes back", () => {
  vi.useFakeTimers({ now: 1000 });
  const { store, say } = made(undefined);
  const contacts = () => store.getState().personal.contacts;
  const row = { list: "contacts", state: "reading", total: 40 } as const;
  say("status", status(5000));
  for (const done of [0, 10, 10, 20]) {
    say("personal", { rows: [{ ...row, done }] });
    vi.advanceTimersByTime(1000);
  }
  // the same figure again is no step
  expect(contacts().pace.map((p) => p.done)).toEqual([0, 10, 20]);
  vi.advanceTimersByTime(20_000);
  say("personal", { rows: [{ ...row, done: 21 }] });
  expect(contacts().pace.map((p) => p.done)).toEqual([21]);
  say("personalFound", { list: "contacts", found, lost: 0 });
  say("personal", { rows: [{ ...row, state: "ready", done: 40 }] });
  expect(contacts()).toMatchObject({ at: 25_000, pace: [], row: { state: "ready" } });
  say("status", status(6000));
  expect(contacts().found).not.toBeNull();
  say("status", status(400));
  expect(contacts()).toEqual({ row: null, found: null, at: null, pace: [] });
  vi.useRealTimers();
});

it("a read stopped or refused gives nothing, its row says why", async () => {
  const data: PersonalData = { found, lost: 0 };
  const read = vi.fn<NonNullable<Core["readPersonal"]>>();
  read.mockResolvedValueOnce(data).mockRejectedValueOnce(new Error("busy"));
  const { store } = made(read);
  await expect(store.getState().readPersonal(["contacts"])).resolves.toBe(data);
  expect(store.getState().personal.contacts.row?.state).toBe("waiting");
  await expect(store.getState().readPersonal(["contacts"])).resolves.toBeNull();
  // nothing else says so where the phone ended under it: no list is left waiting
  expect(store.getState().personal.contacts.row).toMatchObject({ state: "failed", why: "busy" });
  await expect(made(undefined).store.getState().readPersonal(["calls"])).resolves.toBeNull();
});
