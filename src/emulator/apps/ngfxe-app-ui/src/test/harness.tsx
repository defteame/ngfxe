// SPDX-License-Identifier: MPL-2.0
// The unit tests' page: the demo core (or `@ngfxe/core`'s mock behind the app's adapter, `ngMock`), the store over it
// with fake page effects (downloads, pickers, the clock, the preferences), the app rendered in them, and the tests'
// waits.

import { MockCore } from "@ngfxe/core/mock";
import { act, fireEvent, getConfig, render } from "@testing-library/react";
import type { ReactNode } from "react";
import { toast as sonner, type ToastT } from "sonner";
import { onTestFinished, vi } from "vitest";

import { createMockCore, type DemoCore, type MockOptions } from "../core/mock";
import { NO_FEEL, type Feel, type Haptics } from "../core/haptics";
import type { Core, CoreEventName, CoreEvents, Download, PhoneStatus } from "../core/types";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";
import { RELEASE_STAGE } from "../model/stage/rule";
import type { PhoneUi } from "../features/phone/PhoneUi";
import { Pen } from "../model/input/pen";
import { adaptCore } from "../core/wasm";
import { AppProvider } from "../store/context";
import { seenKey } from "../model/privacy/seen";
import { createAppStore, type AppStore, type Deps, type PickWhat } from "../store/store";

/** The page's haptics as a test sees them: what it was asked, in order. */
export interface FakeHaptics extends Haptics {
  /** Each call: `tick`, `tap` (a tap's click taken, and what it answered), `vibrate on|off`, `buzz on|off`, `buzz heard
   *  on|off|none`, `sink given|none`. */
  calls: string[];
  /** Each buzz level it was given, decibels, in order (apart from `calls`: the level is given at the start too). */
  levels: number[];
}

/** Haptics of a device that can do what `feel` says, recording what they are asked. */
export function fakeHaptics(feel: Feel = NO_FEEL): FakeHaptics {
  let armed = false;
  let vibrating = false;
  let buzzing = false;
  const h: FakeHaptics = {
    feel,
    calls: [],
    levels: [],
    tick() {
      h.calls.push("tick");
      armed = feel.tick === "tap";
    },
    takeTap() {
      const was = armed;
      armed = false;
      h.calls.push(`tap ${was ? "taken" : "none"}`);
      return was;
    },
    vibrate(on) {
      vibrating = on;
      h.calls.push(`vibrate ${on ? "on" : "off"}`);
    },
    buzz(on) {
      buzzing = on;
      h.calls.push(`buzz ${on ? "on" : "off"}`);
    },
    buzzHeard(on) {
      h.calls.push(`buzz heard ${on === null ? "none" : on ? "on" : "off"}`);
    },
    buzzAhead(on) {
      h.calls.push(`buzz ahead ${on ? "on" : "off"}`);
    },
    buzzLevel(db) {
      h.levels.push(db);
    },
    sink(node) {
      h.calls.push(`sink ${node === null ? "none" : "given"}`);
    },
    facts: () => ({
      tick: feel.tick,
      vibra: feel.vibra,
      vibrating,
      buzz: { on: buzzing, gain: buzzing ? 1 : 0, sources: buzzing ? 5 : 0 },
    }),
    dispose: () => undefined,
  };
  return h;
}

export interface FakeDeps extends Deps {
  saved: Download[];
  picked: PickWhat[];
  stored: Map<string, string>;
  audioAsked: number;
  haptics: FakeHaptics;
  /** The page's theme changed to one whose stage rule is `rule` (`Deps.onTheme`'s listeners told). */
  switchTheme(rule: ThemeStage): void;
}

/** The page's effects faked, over a browser's kept preferences: a browser that has seen Home and its privacy notice
 *  (`fresh`: one that has seen nothing, for the privacy notice's own tests), so a phone shown at once shows no
 *  notice; a device that can feel what `feel` says (nothing by default); a theme whose stage rule is `stage` (none:
 *  the default theme's). */
export function fakeDeps({
  fresh = false,
  feel = NO_FEEL,
  stage,
}: { fresh?: boolean; feel?: Feel; stage?: ThemeStage } = {}): FakeDeps {
  const stored = new Map<string, string>(fresh ? [] : [[seenKey("home"), "seen"]]);
  let rule: ThemeStage = stage ?? RELEASE_STAGE;
  const themeListeners: (() => void)[] = [];
  const d: FakeDeps = {
    saved: [],
    picked: [],
    stored,
    audioAsked: 0,
    haptics: fakeHaptics(feel),
    save(x) {
      d.saved.push(x);
    },
    audio() {
      d.audioAsked++;
      return null;
    },
    pick(what) {
      d.picked.push(what);
    },
    now: () => Date.now(),
    // the next frame: a timer's turn (the tests' clock runs the mock core on timers too)
    frame: (f) => {
      setTimeout(f, 0);
    },
    prefs: {
      get: (k) => stored.get(k) ?? null,
      set: (k, v) => {
        stored.set(k, v);
      },
    },
    stageRule: () => rule,
    onTheme: (f) => {
      themeListeners.push(f);
    },
    switchTheme: (r) => {
      rule = r;
      for (const f of themeListeners) f();
    },
  };
  return d;
}

export interface Harness {
  core: Core;
  store: AppStore;
  deps: FakeDeps;
}

/** What a started store's page is: `fakeDeps`' options, and `kept`, the preferences an earlier page kept, there
 *  before the store reads them. */
export interface PageOptions {
  fresh?: boolean;
  feel?: Feel;
  stage?: ThemeStage;
  kept?: Record<string, string>;
}

/** The mock core and a started store over it. */
export async function started(
  opts: MockOptions = { tickMs: 20 },
  core: Core = createMockCore(opts),
  { fresh = false, feel = NO_FEEL, stage, kept = {} }: PageOptions = {},
): Promise<Harness> {
  const deps = fakeDeps({ fresh, feel, ...(stage ? { stage } : {}) });
  for (const [k, v] of Object.entries(kept)) deps.stored.set(k, v);
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { core, store, deps };
}

/** The demo core with its events in the test's hand too: `emit` tells the page one, as the core's worker would. */
export function handCore(opts: MockOptions = { tickMs: 20 }): {
  core: DemoCore;
  emit: <K extends CoreEventName>(event: K, payload: CoreEvents[K]) => void;
} {
  const core = createMockCore(opts);
  const told = new Map<CoreEventName, ((payload: unknown) => void)[]>();
  const on = ((event: CoreEventName, f: (payload: unknown) => void) => {
    told.set(event, [...(told.get(event) ?? []), f]);
    return core.on(event, f);
  }) as Core["on"];
  return {
    core: { ...core, on },
    emit: (event, payload) => {
      for (const f of told.get(event) ?? []) f(payload);
    },
  };
}

/** A report of the running phone as it was last told, but for `now`. */
export function reportOf(h: Harness, now: Partial<PhoneStatus>): PhoneStatus {
  const { phone, pulse } = h.store.getState();
  if (phone === null) throw new Error("no phone runs");
  const { pace: _, ...moving } = pulse;
  return { ...phone.status, ...moving, ...now };
}

/** A started store with its phone `key` (none: the store's selected one) powered on and running; no page rendered. */
export async function runningStore(
  key?: string,
  { mock = { tickMs: 20 }, core, ...page }: { mock?: MockOptions; core?: Core | undefined } & PageOptions = {},
): Promise<Harness> {
  const h = await started(mock, core ?? createMockCore(mock), page);
  await h.store.getState().powerOn(key);
  await running(h);
  return h;
}

/** The test page's window `w` wide; with `resize`, the window's resize told, as a browser tells it. */
export function setWindowWidth(w: number, { resize = true }: { resize?: boolean } = {}): void {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: w });
  if (resize) fireEvent(window, new Event("resize"));
}

/** Renders `ui` in the harness's providers. */
export function renderIn(h: Harness, ui: ReactNode) {
  return render(
    <AppProvider store={h.store} core={h.core}>
      {ui}
    </AppProvider>,
  );
}

/** The running phone's own time on by `ms` (its pulse's guest time: a demo phone held still, `still`, is the test's to
 *  move), the page's fake timers by `slower` times as much, a tenth of a second at a time. */
export function guestRuns(h: Harness, ms: number, slower = 1): void {
  const n = Math.max(1, Math.ceil((ms * slower) / 100));
  for (let i = 0; i < n; i++) {
    act(() => {
      h.store.setState(({ pulse }) => ({ pulse: { ...pulse, guest_ms: pulse.guest_ms + ms / n } }));
      vi.advanceTimersByTime((ms * slower) / n);
    });
  }
}

/** Waits until the phone runs (a loaded host takes its time: a minute at most). */
export async function running(h: Harness): Promise<void> {
  const until = Date.now() + 60_000;
  while (h.store.getState().phone?.state !== "running") {
    if (Date.now() > until) throw new Error("the phone did not run");
    await new Promise((ok) => setTimeout(ok, 10));
  }
}

/** `@ngfxe/core`'s mock behind the app's adapter — the core's client shapes without wasm; ended with the test. */
export function ngMock(): Core {
  const c = new MockCore({ macos: false });
  onTestFinished(() => {
    c.dispose();
  });
  return adaptCore(c, { kind: "mock", links: "none" });
}

/** `ms` of the tests' time. */
export function wait(ms: number): Promise<void> {
  return new Promise((ok) => setTimeout(ok, ms));
}

/** Waits until `what()` holds (polled, with what the page renders meanwhile taken in), or throws after `ms`: by
 *  default the suite's wait (Testing Library's `asyncUtilTimeout`, `./setup.ts`), as long as a loaded host takes and
 *  answered as soon as it holds. */
export async function until(what: () => boolean, ms = getConfig().asyncUtilTimeout): Promise<void> {
  const end = Date.now() + ms;
  while (!what()) {
    if (Date.now() > end) throw new Error("waited too long");
    await act(() => wait(5));
  }
}

/** A toast the page asked for, by its title, from sonner's list of every toast asked for, gone or not: a toast is
 *  drawn a timer after it is asked and removed after its lifetime, and on a loaded host both can pass before a test
 *  looks. */
export function toastSaid(title: string): ToastT | undefined {
  return sonner.getHistory().find((t): t is ToastT => "title" in t && wordsOf(t.title) === title);
}

/** A text matcher for words drawn in more than one element (a model's designator in its own span, the kit's
 *  `keepDesignators`): the innermost element whose whole text they are. */
export function wordsAre(words: string): (content: string, el: Element | null) => boolean {
  return (_, el) => el?.textContent === words && ![...el.children].some((c) => c.textContent === words);
}

/** What a toast's title reads, its words as drawn: a model's designator in its span (the kit's `keepDesignators`). */
function wordsOf(n: unknown): string {
  if (typeof n === "string" || typeof n === "number") return String(n);
  if (Array.isArray(n)) return n.map(wordsOf).join("");
  if (n !== null && typeof n === "object" && "props" in n) {
    return wordsOf((n as { props: { children?: unknown } }).props.children);
  }
  return "";
}

/** A phone view's shared parts for a test of its own: a canvas, and the keys the pointers hold (each pointer its own,
 *  as the phone view keeps them). */
export function testPhoneUi(
  hands: PhoneUi["hands"] = { pressKey: () => undefined, command: () => undefined },
): PhoneUi {
  const pointers = new Map<number, number>();
  const ui: Omit<PhoneUi, "acts"> = {
    canvas: document.createElement("canvas"),
    setFiltered: () => undefined,
    hands,
    focusStage: () => undefined,
    stageCame: () => undefined,
    focusBack: () => undefined,
    hover: () => undefined,
    get held() {
      return new Set(pointers.values());
    },
    holding: (pointer) => pointers.get(pointer) ?? null,
    pointers: () => pointers,
    setHeld: (pointer, k) => {
      if (k === null) pointers.delete(pointer);
      else pointers.set(pointer, k);
    },
    keyAt: () => null,
    navAt: () => null,
    penAt: () => null,
    pen: new Pen(() => undefined),
    aims: () => false,
    rocks: new Map(),
    rocked: new Set(),
    pressedAt: new Map(),
    setRocked: () => undefined,
    awaited: null,
    setAwaited: () => undefined,
    flash: () => undefined,
    plug: () => false,
    tick: () => undefined,
    lift: false,
  };
  return Object.defineProperties({ acts: ui }, Object.getOwnPropertyDescriptors(ui)) as unknown as PhoneUi;
}
