// SPDX-License-Identifier: MPL-2.0
// *Full screen*, and what has the whole screen by itself.
//
// On a computer and a tablet it is the page's own (`immersive`, kept in this browser): the bars away, the stage on the
// whole screen, the phone as large as fits, clear of the safe areas, no key under what floats on it; the browser's full
// screen goes with it where there is one. The View menu and the palette turn it on or off, and Escape leaves it where no
// phone key or open overlay takes Escape first. On a phone's window it is the browser's own alone (Android's browsers),
// and is not offered where there is none: an iPhone, an installed page, which has no bars of a browser's.
//
// A phone held on its side (its pose says so) has the whole of a phone's screen whenever the page lies on its side with
// it, whoever turned it (`useLying`), and what the page had before as it stands up. The browser's full screen follows at
// the first touch, as a browser gives it to a press alone.
//
// Either way the bars begin hidden, and the arrow in the corner (`./shell/BarCorner.tsx`) brings them and takes them
// away: one rule (`../../shared/layout/shell.ts`'s `barsOf`), read here (`useBars`).
//
// In the Android app *Full screen* is on until the person turns it off, on every window, and its shell puts Android's own
// bars away with it, on every page (`useAndroidBars`).
//
// An installed app on Android is full screen already (`display_override`). iOS keeps its status bar over a home-screen
// app: Apple's meta tags offer no hidden status bar (`apple-mobile-web-app-status-bar-style`:
// https://developer.apple.com/library/archive/documentation/AppleApplications/Reference/SafariHTMLRef/Articles/MetaTags.html),
// a manifest's `fullscreen` is taken as standalone (https://bugs.webkit.org/show_bug.cgi?id=264218,
// https://bugs.webkit.org/show_bug.cgi?id=280181), and an iPhone gives a page no Fullscreen API.
//
// A full screen may have keys that a browser keeps otherwise (`KEPT_ELSEWHERE`), and asks for them for a phone with a Ctrl
// key: Chrome by its Keyboard Lock (https://wicg.github.io/keyboard-lock/), Safari and Firefox by an option of the
// request, which another browser leaves unread. Held, Esc leaves such a full screen all the same, and the desktop
// app's, where the phone has every key.

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useSyncExternalStore } from "react";

import { tellShell } from "@ngfxe/host-web/transport";
import { useFrame } from "@ngfxe/ui-kit/frame";
import { overlayOpen } from "@ngfxe/ui-kit/overlay";

import { host, inDesktop } from "../../core/env";
import { useApp, useAppStore } from "../../store/context";
import { installStore } from "../../store/install";
import type { Face } from "../../core/types";
import type { AppState } from "../../store/store";
import { barsOf, type Bars } from "../../shared/layout/shell";
import { useShellLayout } from "../../shared/layout/ShellProvider";

const inFull = (doc: Document): boolean => (doc.fullscreenElement ?? null) !== null;

/** Whether *Full screen* is the browser's own alone: on a phone's window, but in the Android app, whose shell has it. */
const browsersAlone = (phoneWindow: boolean): boolean => phoneWindow && host() !== "android";

/** Whether the person's full screen is on: as they set it (`immersive`), on a phone's window the browser's own. */
export function fullNow(
  { immersive }: Pick<AppState, "immersive">,
  phoneWindow: boolean,
  doc: Document = document,
): boolean {
  return browsersAlone(phoneWindow) ? inFull(doc) : immersive;
}

/** Whether *Full screen* has anything to do: on a phone's window only where the browser has bars of its own to hide. */
export function fullOffered(phoneWindow: boolean, doc: Document = document): boolean {
  return !browsersAlone(phoneWindow) || (doc.fullscreenEnabled && !installStore.getState().installed);
}

/** `fullNow`, followed. */
export function useFull(doc: Document = document): boolean {
  const { phoneWindow } = useShellLayout();
  const immersive = useApp((s) => s.immersive);
  const own = useSyncExternalStore(
    useCallback(
      (told: () => void) => {
        doc.addEventListener("fullscreenchange", told);
        return () => {
          doc.removeEventListener("fullscreenchange", told);
        };
      },
      [doc],
    ),
    () => inFull(doc),
  );
  return browsersAlone(phoneWindow) ? own : immersive;
}

/** `useFull` for what offers it: null where it has nothing to do (`fullOffered`). */
export function useFullOffered(): boolean | null {
  const { phoneWindow } = useShellLayout();
  const full = useFull();
  return fullOffered(phoneWindow) ? full : null;
}

/** How the page has its bars now (`barsOf`). */
export function useBars(): Bars {
  const { shell } = useShellLayout();
  const full = useFull();
  const lying = useApp((s) => s.lying !== null);
  const said = useApp((s) => s.barsSaid);
  const collapsed = useApp((s) => s.barCollapsed);
  return useMemo(() => barsOf(shell, { full, lying, said, collapsed }), [shell, full, lying, said, collapsed]);
}

/** Tells the state which way a phone lies on its side with the page (`sideways`: it is held so): on a phone's window
 *  under a finger, the page wider than tall, or standing only while a text field has the system's keyboard. Told before
 *  the page is drawn so, and no longer once the phone is gone; not where its view is only made again. */
export function useLying(sideways: boolean, doc: Document = document): void {
  const store = useAppStore();
  const { turned, fingerOnly } = useShellLayout();
  const { raised, foot } = useFrame();
  const lies = sideways && fingerOnly && (turned || raised === true);
  const side = foot === "left" ? "left" : "right";
  useLayoutEffect(() => {
    const ui = store.getState();
    ui.setLying(!lies ? null : raised === true ? (ui.lying ?? side) : side);
  }, [store, lies, side, raised]);
  const lying = useApp((s) => s.lying);
  useEffect(() => {
    if (lying === null) {
      if (askedBy === "turn") browserFull(null, doc);
      return;
    }
    const touched = () => {
      browserFull("turn", doc, hasCtrl(store.getState()));
    };
    doc.addEventListener("pointerup", touched, { capture: true, once: true });
    return () => {
      doc.removeEventListener("pointerup", touched, { capture: true });
    };
  }, [lying, doc, store]);
  useEffect(
    () => () => {
      if (store.getState().phone !== null) return;
      if (askedBy === "turn") browserFull(null, doc);
      store.getState().setLying(null);
    },
    [store, doc],
  );
}

/** How long Escape is held to leave the desktop app's full screen, ms: about as long as in a browser's. */
export const HOLD_MS = 1500;

/** The keys that a browser keeps from a page outside such a full screen: Esc, and with Ctrl a new window, a new tab and
 *  the tab's end. */
const KEPT_ELSEWHERE = ["Escape", "KeyN", "KeyT", "KeyW"];

/** What browsers have for it that TypeScript's own types don't. */
interface KeyboardLock {
  keyboard?: { lock?: (codes: string[]) => Promise<void>; unlock?: () => void };
}

/** The keyboard lock of the browser that shows `doc`, where it has one. */
const keyboardOf = (doc: Document) => (doc.defaultView?.navigator as KeyboardLock | undefined)?.keyboard;

/** What the page asked the browser for its full screen for, the person's press or a phone turned on its side; null:
 *  nothing, and it is not the page's to leave. */
let askedBy: "person" | "turn" | null = null;

/** The browser's own full screen, for one of the two, or left (null): asked for where there is one (never in an app of
 *  its own, nor on an iPhone), inside a press, without a word where the browser refuses, with the keys a browser keeps
 *  otherwise for a phone with a Ctrl key (`ctrl`); left only where the page asked for it, also where it comes after the
 *  page no longer wants it. */
function browserFull(by: "person" | "turn" | null, doc: Document, ctrl = false): void {
  if (host() !== "browser") return;
  const leave = () => {
    keyboardOf(doc)?.unlock?.();
    if (inFull(doc)) doc.exitFullscreen().catch(() => undefined);
  };
  if (by === null) {
    if (askedBy !== null) leave();
    askedBy = null;
    return;
  }
  const root = doc.documentElement;
  if (!doc.fullscreenEnabled || inFull(doc) || typeof root.requestFullscreen !== "function") return;
  askedBy = by;
  root.requestFullscreen(ctrl ? ({ keyboardLock: "browser" } as FullscreenOptions) : undefined).then(
    () => {
      if (askedBy === null) leave();
      else if (ctrl)
        keyboardOf(doc)
          ?.lock?.(KEPT_ELSEWHERE)
          .catch(() => undefined);
    },
    () => {
      askedBy = null;
    },
  );
}

/** What the full screen reads of the app: its phone, if any. */
type WithPhone = { phone?: { face: Pick<Face, "typing"> } | null };

/** Whether the app's phone has a Ctrl key. */
const hasCtrl = (app: WithPhone): boolean => app.phone?.face.typing?.ctrl !== undefined;

/** Full screen turned on or off by the person (a menu item, the palette), the browser's own with it. */
export function setImmersiveFrom(
  app: Pick<AppState, "setImmersive"> & WithPhone,
  on: boolean,
  doc: Document = document,
): void {
  app.setImmersive(on);
  browserFull(on ? "person" : null, doc, hasCtrl(app));
}

/** In the Android app: Android's own bars are away in full screen, on every page and from the start, and while a phone
 *  lies on its side with the page. The shell does it, and puts them away again whenever Android brought them back. */
export function useAndroidBars(): void {
  const away = useApp((s) => s.immersive || s.lying !== null);
  useEffect(() => {
    tellShell(away ? "!bars away" : "!bars there");
  }, [away]);
}

/** The browser leaving the full screen that the page asked for (a swipe, Escape) turns the page's own off. */
export function useFullscreenLeft(doc: Document = document): void {
  const store = useAppStore();
  const latest = useRef(store);
  useEffect(() => {
    latest.current = store;
  });
  useEffect(() => {
    const left = () => {
      if (inFull(doc) || askedBy === null) return;
      askedBy = null;
      keyboardOf(doc)?.unlock?.();
      latest.current.getState().setImmersive(false);
    };
    doc.addEventListener("fullscreenchange", left);
    return () => {
      doc.removeEventListener("fullscreenchange", left);
    };
  }, [doc]);
}

/** Escape leaves the full screen (`on`), unless the phone took it (a key map binding: the key listener prevented its
 *  default, `../../app/keyListeners.ts`) or an open menu, dialog or list owns the keys. In the desktop app one held for
 *  `HOLD_MS` leaves it though the phone took it. */
export function useEscapeLeaves(on: boolean, win: Window = window): void {
  const store = useAppStore();
  const latest = useRef(store);
  useEffect(() => {
    latest.current = store;
  });
  useEffect(() => {
    if (!on) return;
    let since = 0;
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      if (!e.repeat) since = e.timeStamp;
      const held = inDesktop() && e.repeat && e.timeStamp - since >= HOLD_MS;
      if (e.defaultPrevented && !held) return;
      // an open overlay owns the keys: its Escape closes it
      if (overlayOpen()) return;
      setImmersiveFrom(latest.current.getState(), false, win.document);
    };
    win.addEventListener("keydown", key);
    return () => {
      win.removeEventListener("keydown", key);
    };
  }, [on, win]);
}
