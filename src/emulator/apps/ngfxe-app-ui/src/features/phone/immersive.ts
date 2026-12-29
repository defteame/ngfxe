// SPDX-License-Identifier: MPL-2.0
// The running phone's immersive view, *Full screen* in the menus: the top and status bars away, the stage on the whole screen (the phone as large
// as fits, clear of the safe areas, no key under what floats on it), and a small handle at the top edge or a tap on the
// stage's ground (outside every key's area: `./stage/stageHit.ts`) bringing the bars back for PEEK_MS (kept while a
// menu is open or the bars have focus).
//
// On by default in an installed app on a phone, off elsewhere; the View menu and the palette turn it on or off, kept in
// this browser, and Escape leaves it where no phone key or open overlay takes Escape first. A phone held on its side
// (its pose says so) has the whole of a phone's screen whenever the page lies on its side with it, whoever turned it:
// the view comes on by itself then and is over as the page stands up, and what the person says of it meanwhile holds
// until then (`isImmersive`, `useLying`).
//
// Where the browser has real full screen (Android's Chrome, a computer's browser), it goes with the view
// (`browserFull`): asked for by the press that turns the view on, or, where the view came by itself, by the first touch
// after it, as a browser gives it to a press alone; left with it; and the browser leaving it (a swipe, Escape) turns the
// view off. An installed app on
// Android is full screen already (`display_override`). iOS keeps its status bar over a home-screen app: Apple's meta
// tags offer no hidden status bar (`apple-mobile-web-app-status-bar-style`:
// https://developer.apple.com/library/archive/documentation/AppleApplications/Reference/SafariHTMLRef/Articles/MetaTags.html),
// a manifest's `fullscreen` is taken as standalone (https://bugs.webkit.org/show_bug.cgi?id=264218,
// https://bugs.webkit.org/show_bug.cgi?id=280181), and an iPhone gives a page no Fullscreen API.
//
// A full screen may have keys that a browser keeps otherwise (`KEPT_ELSEWHERE`), and asks for them for a phone with a Ctrl
// key: Chrome by its Keyboard Lock (https://wicg.github.io/keyboard-lock/), Safari and Firefox by an option of the
// request, which another browser leaves unread. Held, Esc leaves such a full screen all the same.

import { useEffect, useLayoutEffect, useRef } from "react";
import { useStore } from "zustand";

import { useFrame } from "@ngfxe/ui-kit/frame";
import { overlayOpen } from "@ngfxe/ui-kit/overlay";

import { inDesktop } from "../../core/env";
import { useApp, useAppStore } from "../../store/context";
import { installStore } from "../../store/install";
import type { Face } from "../../core/types";
import type { AppState } from "../../store/store";
import { useShellLayout } from "../../shared/layout/ShellProvider";

/** How long the bars stay back after the handle or the ground brought them, ms. */
export const PEEK_MS = 4000;

/** Whether the immersive view is on: as it is while a phone lies on its side with the page (`lyingImmersive`), else as
 *  the person set it (`immersive`), else in an installed app (`installed`) on a phone (a touch screen and a phone's
 *  window), never elsewhere. */
export function isImmersive(
  { lyingImmersive, immersive }: Pick<AppState, "lyingImmersive" | "immersive">,
  at: { installed: boolean; touch: boolean; phoneWindow: boolean },
): boolean {
  return lyingImmersive ?? immersive ?? (at.installed && at.touch && at.phoneWindow);
}

/** `isImmersive`, followed. */
export function useImmersive(): boolean {
  const lyingImmersive = useApp((s) => s.lyingImmersive);
  const immersive = useApp((s) => s.immersive);
  const installed = useStore(installStore, (s) => s.installed);
  const touch = useStore(installStore, (s) => s.touch);
  const { phoneWindow } = useShellLayout();
  return isImmersive({ lyingImmersive, immersive }, { installed, touch, phoneWindow });
}

/** Tells the state whether a phone lies on its side with the page (`sideways`: it is held so): on a phone's window
 *  under a finger, the page wider than tall, or standing only while a text field has the system's keyboard. Told before
 *  the page is drawn so, and no longer once the phone is gone; not where its view is only made again. */
export function useLying(sideways: boolean, doc: Document = document): void {
  const store = useAppStore();
  const { turned, fingerOnly } = useShellLayout();
  const { raised } = useFrame();
  const lies = sideways && fingerOnly && (turned || raised === true);
  useLayoutEffect(() => {
    store.getState().setLying(lies);
  }, [store, lies]);
  const on = useApp((s) => s.lyingImmersive);
  useEffect(() => {
    if (on !== true) return;
    const touched = () => {
      browserFull(true, doc, hasCtrl(store.getState()));
    };
    doc.addEventListener("pointerup", touched, { capture: true, once: true });
    return () => {
      doc.removeEventListener("pointerup", touched, { capture: true });
    };
  }, [on, doc, store]);
  const immersive = useImmersive();
  useEffect(() => {
    if (!immersive) browserFull(false, doc);
  }, [immersive, doc]);
  useEffect(
    () => () => {
      if (store.getState().phone !== null) return;
      if (store.getState().lyingImmersive !== null) browserFull(false, doc);
      store.getState().setLying(false);
    },
    [store, doc],
  );
}

/** How far the status bar reaches into the stage while the bars are back (`bar`: its height; `safeBottom`: the bottom
 *  safe area, which the stage keeps clear of itself): what stands at the stage's foot rises by, so the bar never
 *  covers it, whole CSS pixels. */
export function barLift(bar: number, safeBottom: number): number {
  return Math.max(0, Math.ceil(bar - safeBottom));
}

/** The keys that a browser keeps from a page outside such a full screen: Esc, and with Ctrl a new window, a new tab and
 *  the tab's end. */
const KEPT_ELSEWHERE = ["Escape", "KeyN", "KeyT", "KeyW"];

/** What browsers have for it that TypeScript's own types don't. */
interface KeyboardLock {
  keyboard?: { lock?: (codes: string[]) => Promise<void>; unlock?: () => void };
}

/** The keyboard lock of the browser that shows `doc`, where it has one. */
const keyboardOf = (doc: Document) => (doc.defaultView?.navigator as KeyboardLock | undefined)?.keyboard;

/** Whether the page asked for full screen with the immersive view (and so leaves it with it). */
let askedFullscreen = false;

/** The browser's own full screen, on or off: asked for where there is one (never in the desktop app, nor on an iPhone),
 *  inside a press, without a word where the browser refuses, with the keys a browser keeps otherwise for a phone with a
 *  Ctrl key (`ctrl`); left only where the page asked for it, also where it comes after the page no longer wants it. */
function browserFull(on: boolean, doc: Document, ctrl = false): void {
  if (inDesktop()) return;
  const leave = () => {
    keyboardOf(doc)?.unlock?.();
    if (doc.fullscreenElement !== null) doc.exitFullscreen().catch(() => undefined);
  };
  if (!on) {
    if (askedFullscreen) leave();
    askedFullscreen = false;
    return;
  }
  const root = doc.documentElement;
  if (!doc.fullscreenEnabled || doc.fullscreenElement !== null || typeof root.requestFullscreen !== "function") return;
  askedFullscreen = true;
  root.requestFullscreen(ctrl ? ({ keyboardLock: "browser" } as FullscreenOptions) : undefined).then(
    () => {
      if (!askedFullscreen) leave();
      else if (ctrl)
        keyboardOf(doc)
          ?.lock?.(KEPT_ELSEWHERE)
          .catch(() => undefined);
    },
    () => {
      askedFullscreen = false;
    },
  );
}

/** What the full screen reads of the app: its phone, if any. */
type WithPhone = { phone?: { face: Pick<Face, "typing"> } | null };

/** Whether the app's phone has a Ctrl key. */
const hasCtrl = (app: WithPhone): boolean => app.phone?.face.typing?.ctrl !== undefined;

/** The immersive view turned on or off by the person (a menu item, the palette), and the browser's full screen with
 *  it. */
export function setImmersiveFrom(
  app: Pick<AppState, "setImmersive"> & WithPhone,
  on: boolean,
  doc: Document = document,
): void {
  app.setImmersive(on);
  browserFull(on, doc, hasCtrl(app));
}

/** The browser leaving the full screen the view asked for (a swipe, Escape) turns the view off. */
export function useFullscreenLeft(doc: Document = document): void {
  const store = useAppStore();
  const latest = useRef(store);
  useEffect(() => {
    latest.current = store;
  });
  useEffect(() => {
    const left = () => {
      if (doc.fullscreenElement !== null || !askedFullscreen) return;
      askedFullscreen = false;
      keyboardOf(doc)?.unlock?.();
      latest.current.getState().setImmersive(false);
    };
    doc.addEventListener("fullscreenchange", left);
    return () => {
      doc.removeEventListener("fullscreenchange", left);
    };
  }, [doc]);
}

/** Escape leaves the immersive view (`on`), unless the phone took it (a key map binding: the key listener prevented its
 *  default, `../../app/keyListeners.ts`) or an open menu, dialog or list owns the keys. */
export function useEscapeLeaves(on: boolean, win: Window = window): void {
  const store = useAppStore();
  const latest = useRef(store);
  useEffect(() => {
    latest.current = store;
  });
  useEffect(() => {
    if (!on) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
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
