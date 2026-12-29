// SPDX-License-Identifier: MPL-2.0
// The store and the core in React: one of each per page (a test makes its own), handed down by context; the state
// read by selectors.

import { createContext, useContext, useRef, useSyncExternalStore, type ReactNode } from "react";
import { useStore } from "zustand";

import type { Capability, Core } from "../core/types";
import { hostCan } from "./can";
import type { AppState, AppStore } from "./store";
import { where, type Where } from "../model/library/words";

interface Ctx {
  store: AppStore;
  core: Core;
}

const AppContext = createContext<Ctx | null>(null);

export function AppProvider({ store, core, children }: { store: AppStore; core: Core; children: ReactNode }) {
  return <AppContext value={{ store, core }}>{children}</AppContext>;
}

function useCtx(): Ctx {
  const c = useContext(AppContext);
  if (!c) throw new Error("no AppProvider above");
  return c;
}

/** The page's store (for actions called outside a render: listeners, effects). */
export function useAppStore(): AppStore {
  return useCtx().store;
}

/** The page's core (for what is not state: the display, the keys, the key-map checks). */
export function useCore(): Core {
  return useCtx().core;
}

/** Whether the core's host can do `cap` (its `ready`'s capabilities: the app shows what the host has, never asking
 *  which host it is); true until the core has said. */
export function useCan(cap: Capability): boolean {
  return useApp((s) => canDo(s, cap));
}

/** `useCan` outside a render (a command list made from the state). */
export function canDo(s: AppState, cap: Capability): boolean {
  return s.info?.capabilities.includes(cap) ?? true;
}

/** Whether the pickers are offered: the page's own (`import`: the files' bytes taken into storage) or the host's
 *  dialogs (`host_dialogs`: the files taken in by path). */
export function canPick(s: AppState): boolean {
  return canDo(s, "import") || canDo(s, "host_dialogs");
}

/** Where the person's things are, in the host's words (`../model/library/words`' `where`): *this computer*, *this
 *  device* or *this browser*. */
export function useWhere(): Where {
  return where(useApp((s) => hostCan(s, "host_files")));
}

/** `canPick` in a render. */
export function usePicks(): boolean {
  return useApp(canPick);
}

/** A slice of the state; the component renders again when it changes (compared with `Object.is`). */
export function useApp<T>(selector: (s: AppState) => T): T {
  return useStore(useCtx().store, selector);
}

/** A value made from the state (a placement's commands, a new array each time); the component renders again only when
 *  `same` says it changed. */
export function useAppSame<T>(make: (s: AppState) => T, same: (a: T, b: T) => boolean): T {
  const store = useCtx().store;
  const last = useRef<{ value: T } | null>(null);
  const read = () => {
    const value = make(store.getState());
    if (last.current !== null && same(last.current.value, value)) return last.current.value;
    last.current = { value };
    return value;
  };
  return useSyncExternalStore(store.subscribe, read, read);
}
